//! Isolated input area component with its own Entity and render cycle.
//!
//! This component is designed for performance: when the user types,
//! only this component re-renders, NOT the parent app.

mod dictation;
mod emoji_names;
mod giphy;
mod link_preview;
mod mentions;
mod picker;
mod reply_part;
mod typed_at;

pub(crate) use dictation::{language_choices, megabytes, save_language, voice};
pub use reply_part::{POLL_BARS, ReplyPicture, ReplyTarget, WAVE_BARS};

use std::{cell::Cell, rc::Rc, time::Duration};

use wacore::time::Instant;

use gpui::{
    App, Corners, Entity, EntityInputHandler as _, EventEmitter, Focusable as _, Pixels, Task,
    WeakEntity, Window, div, prelude::*,
};
use gpui_component::{
    ActiveTheme, Disableable as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants},
    input::{Enter, InputEvent, InputState, Textarea, TextareaState},
};

use crate::components::{
    ProductIcon, command_button::CommandButton, floating_bar::floating_surface, parts,
};
use crate::motion::Reveal;
use crate::platform::picker::AttachmentCategory;
use crate::theme::{ActiveProductTheme as _, Metrics};

/// Events emitted by the input area to communicate with the parent app.
#[derive(Clone, Debug)]
pub enum InputAreaEvent {
    /// What is written changed.
    Edited,
    /// User wants to send the current message
    SendMessage(
        String,
        velo_core::OutgoingMentions,
        velo_core::MentionedText,
        Option<Box<velo_core::LinkPreview>>,
    ),
    /// A link was written: ask its site what it is, for the preview.
    PreviewLink(String),
    /// User picked an attachment category from the composer menu.
    ///
    /// Which conversation is the app's to know, and the files are chosen
    /// after the press — a dialog the composer neither owns nor waits for.
    AttachFiles(AttachmentCategory),
    AttachGiphy(String),
    /// Write a poll for the open chat.
    CreatePoll,
    /// Share one of your contacts as a card.
    ShareContact,
    /// Take a photo with the camera and send it.
    TakePhoto,
    /// Add sticker packs from a file or a link.
    ImportStickers,
    /// Choose a picture and make a sticker of it.
    CreateSticker,
    /// Put a sticker among the favourites, or take it out.
    FavouriteSticker(PickerSticker),
    /// Take a sticker out of one of the person's own packs.
    RemoveSticker(String),
    /// Choose a time to send this text instead of sending it now.
    ScheduleText(String),
    /// Send the files waiting here, with the text as their caption. The text
    /// stays until the parent has taken them.
    SendFiles(
        String,
        velo_core::OutgoingMentions,
        velo_core::MentionedText,
    ),
    /// Ask the parent to paste clipboard media after it reserves the
    /// incoming-file slot.
    PasteMedia(gpui::ClipboardItem),
    /// User started PTT recording
    StartRecording,
    /// User stopped PTT recording (send the audio)
    StopRecording,
    /// Typing indicator: user started typing
    StartedTyping,
    /// Typing indicator: user stopped typing (timeout)
    StoppedTyping,
    /// User discarded the recording instead of sending it.
    CancelRecording,
    /// User dropped the reply they were composing.
    CancelReply,
    CancelEdit,
    /// Show the messages waiting to be sent to this chat.
    OpenScheduled,
    /// The emoji panel opened: the app hands it the stickers and GIFs it has.
    PickerOpened,
    /// The `@` list shows other people: the app hands it their pictures.
    MentionsInSight,
    /// One of Velo's built-in stickers, by name, for the open chat.
    SendBuiltinSticker(String),
    /// A sticker or GIF from the panel, sent again to the open chat.
    SendExisting {
        chat_jid: String,
        message_id: String,
    },
}

/// A sticker or GIF the panel can send again: one already in a chat.
#[derive(Clone)]
pub struct PickerMedia {
    pub chat_jid: String,
    pub message_id: String,
    pub sticker: bool,
    pub favourite: bool,
    /// Who sent it, or the chat: what the panel's search matches.
    pub label: String,
    pub image: std::sync::Arc<gpui::Image>,
    /// Set for one of Velo's own stickers: its name in the built-in packs.
    pub builtin: Option<String>,
}

/// Which sticker of the panel is meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerSticker {
    /// Built in, or from an own pack, by name.
    Pack(String),
    /// One in a chat.
    Message {
        chat_jid: String,
        message_id: String,
    },
}

/// What a row of the attachment card does when pressed.
#[derive(Clone)]
enum AttachChoice {
    Files(AttachmentCategory),
    Event(InputAreaEvent),
    Schedule,
}

/// Which page of the emoji panel is showing.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum PickerTab {
    #[default]
    Emoji,
    Stickers,
    Gifs,
    Giphy,
}

impl PickerTab {
    fn key(self) -> &'static str {
        match self {
            Self::Emoji => "emoji",
            Self::Stickers => "stickers",
            Self::Gifs => "gifs",
            Self::Giphy => "giphy",
        }
    }
}

/// Typing indicator state with debouncing.
#[derive(Default)]
enum TypingState {
    #[default]
    Idle,
    /// Currently typing - stores the instant of the last keystroke
    Composing(Instant),
}

/// Timeout before sending "paused" after typing stops (matches WhatsApp Web)
const TYPING_PAUSED_TIMEOUT: Duration = Duration::from_millis(2500);
/// How often the typing monitor checks for timeout
const TYPING_MONITOR_INTERVAL: Duration = Duration::from_millis(500);

/// The message being replied to, while it is being composed.
#[derive(Clone, Debug)]
pub struct ReplyDraft {
    pub message_id: String,
    pub sender: String,
    pub sender_name: String,
    /// A display role, never a translated name stored in the outgoing quote.
    pub sender_is_self: bool,
    pub preview: String,
    /// What the message being answered *is*, so the quote sent to the other
    /// side is a photo rather than the word "Photo".
    ///
    /// The preview is a label a human reads; this is what the recipient's
    /// client draws. Dropped here, the kind-aware quote builder in the
    /// session had nothing to be aware of.
    pub kind: Option<velo_core::QuotedKind>,
    /// The group the message is in, when it is answered in private.
    pub from_chat: Option<String>,
}

impl ReplyDraft {
    pub fn sender_label(&self, language: crate::i18n::Language) -> &str {
        if self.sender_is_self {
            language.text(crate::i18n::TextKey::You)
        } else {
            &self.sender_name
        }
    }
}

impl From<ReplyDraft> for velo_core::QuotedMessage {
    /// One conversion, so the two send paths cannot disagree about what a
    /// reply quotes. They each built this by hand and both hard-coded the
    /// kind away, which left the kind-aware quote builder in the session
    /// with nothing to work from.
    fn from(draft: ReplyDraft) -> Self {
        Self {
            message_id: draft.message_id,
            sender: draft.sender,
            sender_name: draft.sender_name,
            preview: draft.preview,
            kind: draft.kind,
            from_status: false,
            from_chat: draft.from_chat,
        }
    }
}

/// How far the field grows before it starts scrolling instead.
///
/// Five lines is the design's number, and it is about where a composer stops
/// being a composer: past that the message wants the whole pane, not a
/// growing strip pushing the conversation off the top.
const COMPOSER_MIN_ROWS: usize = 1;
const COMPOSER_MAX_ROWS: usize = 5;

/// Isolated input area view with its own render cycle.
/// When the user types, only this component re-renders.
pub struct InputAreaView {
    /// The field itself. A textarea rather than a single line: a message is
    /// not always one, and the design asks it to grow with what is typed.
    input: Entity<TextareaState>,
    emoji_open: bool,
    emoji_names: emoji_names::Picker,
    /// Whether the attachment card is open.
    attach_open: bool,
    attach_index: usize,
    attach_focus: gpui::FocusHandle,
    attach_menu_focus: gpui::FocusHandle,
    /// Quick replies matching the `/word` being typed.
    quick_matches: Vec<(String, String)>,
    mentions: mentions::Picker,
    emoji_search: Entity<InputState>,
    picker_tab: PickerTab,
    online: giphy::Picker,
    recent_media: Vec<PickerMedia>,
    /// Which sticker shelf is showing: a built-in pack, or `None` for the
    /// ones from your chats.
    sticker_pack: Option<gpui::SharedString>,
    language: crate::i18n::Language,
    /// Whether PTT recording is active
    is_recording: bool,
    editing: bool,
    edit_pending: bool,
    /// The connection a message would go out on is still being made.
    waiting: bool,
    /// Files wait above the box, so the text is their caption.
    files_waiting: bool,
    /// Drawn as the caption field of an open picture: text and Send only.
    caption_only: bool,
    placeholder: &'static str,
    /// When the current recording started, for the elapsed counter.
    recording_started_at: Option<Instant>,
    /// Last 3.2 seconds of measured microphone levels at 10 Hz.
    levels: [f32; 32],
    /// The message being replied to, if any, and what it looks like.
    reply: Option<(ReplyDraft, ReplyTarget)>,
    /// The message being edited as it was, in one line.
    original: gpui::SharedString,
    /// What the part above the box shows. It outlives what it shows by the
    /// time it takes to go back behind the box.
    part: Option<reply_part::Part>,
    reveal: Reveal,
    /// The field was reached with the keyboard, which the box then says with
    /// a line around it. A click says it by itself.
    keyboard_focus: bool,
    /// The field had the focus when the window lost it, and gets it back
    /// without anybody pressing a key for it.
    focus_away: bool,
    /// Messages waiting to be sent to this chat, and when the next one goes.
    scheduled: Option<(usize, i64)>,
    link: link_preview::Draft,
    /// The slot height the layout allotted. `None` before the first layout
    /// pass, where the metrics' default is the right answer.
    height: Option<gpui::Pixels>,
    /// Pointer target size for this breakpoint — bigger on touch.
    touch_target: Option<gpui::Pixels>,
    /// What [`Self::reaches`] tells.
    reaches: Rc<Cell<gpui::Pixels>>,
    /// Typing indicator state
    typing_state: TypingState,
    /// Task that monitors typing state
    #[allow(dead_code)]
    typing_monitor_task: Option<Task<()>>,
    /// Whether a voice note can be recorded here at all.
    ///
    /// Asked once rather than per frame: on the web the answer is whether the
    /// browser has an Opus encoder, which is a `AudioEncoder` constructed,
    /// configured and closed, real work, on every render of the composer,
    /// for a value that cannot change while the tab is open.
    can_record: bool,
    /// Voice-effect chips stay behind this control until asked for.
    voice_fx_open: bool,
    dictation: dictation::Dictation,
    place: typed_at::BoxPlace,
}

impl EventEmitter<InputAreaEvent> for InputAreaView {}

impl InputAreaView {
    pub fn init_bindings(cx: &mut App) {
        emoji_names::init_bindings(cx);
        mentions::init_bindings(cx);
        // Only this textarea treats Control+Enter as a newline. Other fields
        // retain the component library's secondary-confirm shortcut.
        cx.bind_keys([gpui::KeyBinding::new(
            "ctrl-enter",
            Enter {
                secondary: false,
                shift: true,
            },
            Some("MessageComposer > Input"),
        )]);
    }

    /// Create a new input area view
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Enter sends and Shift+Enter breaks the line, which is what
        // `submit_on_enter` means here; the field grows from one line to five
        // and scrolls past that rather than pushing the timeline off screen.
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(COMPOSER_MIN_ROWS, COMPOSER_MAX_ROWS)
                .submit_on_enter(true)
                .placeholder(crate::tr!(TypeAMessage))
        });

        // Subscribe to input events (for Enter key to send, etc.)
        cx.subscribe_in(&input, window, Self::handle_input_event)
            .detach();

        let emoji_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(super::emoji_grid::placeholder()));
        cx.subscribe(&emoji_search, |view, _, event: &InputEvent, cx| {
            if view.picker_tab == PickerTab::Giphy && matches!(event, InputEvent::Change) {
                view.online = Default::default();
            }
            cx.notify();
        })
        .detach();
        Self {
            emoji_open: false,
            emoji_names: Default::default(),
            attach_open: false,
            attach_index: 0,
            attach_focus: cx.focus_handle().tab_stop(true),
            attach_menu_focus: cx.focus_handle(),
            quick_matches: Vec::new(),
            mentions: Default::default(),
            emoji_search,
            picker_tab: PickerTab::default(),
            online: Default::default(),
            recent_media: Vec::new(),
            sticker_pack: None,
            input,
            language: crate::i18n::Language::current(),
            is_recording: false,
            editing: false,
            edit_pending: false,
            waiting: false,
            files_waiting: false,
            caption_only: false,
            placeholder: crate::tr!(TypeAMessage),
            recording_started_at: None,
            levels: [0.; 32],
            reply: None,
            original: Default::default(),
            part: None,
            reveal: Default::default(),
            keyboard_focus: false,
            focus_away: false,
            scheduled: None,
            link: Default::default(),
            height: None,
            touch_target: None,
            reaches: Rc::default(),
            typing_state: TypingState::default(),
            typing_monitor_task: None,
            // Whether the browser has an Opus encoder, which is the one
            // thing that can make this control a promise it cannot keep.
            // Where it does, every arrangement a page can be in has somewhere
            // to send what it encodes: a daemon over the bridge, the tab
            // holding the account, or the page's own session.
            can_record: velo_audio::can_record(),
            voice_fx_open: false,
            dictation: Default::default(),
            place: Default::default(),
        }
    }

    /// Handle input events (Enter, Change, etc.)
    fn handle_input_event(
        &mut self,
        _input: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { shift: false, .. } => {
                if self.mentions.visible() {
                    self.accept_mention(window, cx);
                } else if self.emoji_names.visible() {
                    self.accept_emoji_name(window, cx);
                } else {
                    self.submit_input(window, cx);
                }
            }
            InputEvent::Change => {
                // Handle typing indicator - minimal work, no notify
                self.on_keystroke(cx);
                cx.emit(InputAreaEvent::Edited);
                self.follow_quick_replies(window, cx);
                self.refresh_mentions(cx);
                self.refresh_emoji_names(cx);
                self.follow_link(cx);
            }
            InputEvent::Focus => {
                if !std::mem::take(&mut self.focus_away) {
                    self.keyboard_focus = window.last_input_was_keyboard();
                }
                cx.notify();
            }
            InputEvent::Blur => {
                self.focus_away = !window.is_window_active();
                self.dismiss_mentions(cx);
                self.dismiss_emoji_names(cx);
                cx.notify();
            }
            _ => {}
        }
    }

    /// Quick replies: `/shortcut` followed by a space becomes its text, and
    /// while a `/word` is being typed the matching ones are offered above
    /// the field.
    fn follow_quick_replies(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().to_string();
        if !text.starts_with('/') {
            if !self.quick_matches.is_empty() {
                self.quick_matches.clear();
                cx.notify();
            }
            return;
        }
        let labs = crate::labs::current();
        if let Some(shortcut) = text.strip_suffix(' ')
            && !shortcut.contains(char::is_whitespace)
            && let Some(expansion) = labs.quick_reply(shortcut)
        {
            let expansion = expansion.to_string();
            self.input
                .update(cx, |state, cx| state.set_value(&expansion, window, cx));
            self.quick_matches.clear();
            cx.notify();
            return;
        }
        let typed = text.trim_start_matches('/').to_lowercase();
        let matches: Vec<(String, String)> = if text.contains(char::is_whitespace) {
            Vec::new()
        } else {
            labs.quick_replies
                .iter()
                .filter(|(name, _)| {
                    name.trim_start_matches('/')
                        .to_lowercase()
                        .starts_with(&typed)
                })
                .take(5)
                .cloned()
                .collect()
        };
        if matches != self.quick_matches {
            self.quick_matches = matches;
            cx.notify();
        }
    }

    /// Open the `@` picker on a synthetic `@`, for the isolated review window.
    #[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
    pub(crate) fn review_open_mentions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.swap_text("@", window, cx);
    }

    /// The states a review window has no key or pointer to reach.
    #[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
    pub(crate) fn review_state(&mut self, state: &str, cx: &mut Context<Self>) {
        match state {
            "emoji" => self.emoji_open = true,
            "focus" => {
                self.keyboard_focus = true;
                // The window giving it the focus is not a click.
                self.focus_away = true;
            }
            _ => {}
        }
        cx.notify();
    }

    /// Put a quick reply's text in the field.
    fn use_quick_reply(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |state, cx| state.set_value(&text, window, cx));
        self.quick_matches.clear();
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    /// Handle a keystroke - updates typing state
    /// Does NOT call cx.notify() to avoid triggering parent re-renders
    fn on_keystroke(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();

        match self.typing_state {
            TypingState::Idle => {
                // First keystroke - start typing
                self.typing_state = TypingState::Composing(now);
                // Emit event to parent (they handle their own notification)
                cx.emit(InputAreaEvent::StartedTyping);
                self.start_typing_monitor(cx);
            }
            TypingState::Composing(_) => {
                // Already typing - just update the timestamp (O(1), no allocations)
                // NO notification needed - just internal state update
                self.typing_state = TypingState::Composing(now);
            }
        }
    }

    /// Start the typing monitor task
    fn start_typing_monitor(&mut self, cx: &mut Context<Self>) {
        self.typing_monitor_task = None;

        self.typing_monitor_task = Some(cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            loop {
                crate::platform::sleep(TYPING_MONITOR_INTERVAL).await;

                let should_stop = entity
                    .update(cx, |view, cx| {
                        let TypingState::Composing(last_keystroke) = view.typing_state else {
                            return true;
                        };
                        if last_keystroke.elapsed() >= TYPING_PAUSED_TIMEOUT {
                            view.stop_typing_internal(cx);
                            return true;
                        }
                        false
                    })
                    .unwrap_or(true);

                if should_stop {
                    break;
                }
            }
        }));
    }

    fn stop_typing_internal(&mut self, cx: &mut Context<Self>) {
        if matches!(self.typing_state, TypingState::Composing(_)) {
            cx.emit(InputAreaEvent::StoppedTyping);
        }
        self.typing_state = TypingState::Idle;
        self.typing_monitor_task = None;
    }

    /// Reset typing state without emitting StoppedTyping (called by parent on
    /// chat switch, which routes the paused presence itself); otherwise the
    /// state machine would stay Composing and swallow the first keystroke's
    /// StartedTyping in the newly selected chat.
    /// The composer's focus target.
    ///
    /// Exposed as a handle rather than a `focus()` helper because focusing
    /// needs `&mut App`, which the caller already holds; returning the handle
    /// keeps this borrow read-only and lets the caller decide when to move
    /// focus.
    pub fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    pub fn reset_typing(&mut self) {
        self.typing_state = TypingState::Idle;
        self.typing_monitor_task = None;
    }

    /// Swap the composed text on chat switch: install the target chat's draft
    /// and hand the outgoing chat's draft back to the parent, so unsent text
    /// never rides along to a different recipient.
    pub fn swap_text(
        &mut self,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> String {
        self.swap_content(new_text.into(), window, cx)
            .text()
            .to_string()
    }

    /// What is written now, mentions included.
    pub fn content(&self, cx: &App) -> gpui_component::input::InputContent {
        self.input.read(cx).content()
    }

    pub fn swap_content(
        &mut self,
        content: gpui_component::input::InputContent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_component::input::InputContent {
        // Before the draft is read: what was dictated goes with its chat.
        self.end_dictation(window, cx);
        self.dismiss_mentions(cx);
        self.dismiss_emoji_names(cx);
        let old = self.input.read(cx).content();
        self.input.update(cx, |state, cx| {
            // Multi-line `set_value` parks the caret at the start. A restored
            // draft is continued from its end, including an unfinished `@`.
            let end = position_at(content.text(), content.text().len());
            state.set_value(content, window, cx);
            state.set_cursor_position(end, window, cx);
        });
        self.voice_fx_open = false;
        self.refresh_mentions(cx);
        self.refresh_emoji_names(cx);
        self.follow_link(cx);
        old
    }

    /// Read, trim-check, clear and emit the composed message (Enter and the
    /// send button share this path).
    fn submit_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The text stays where it is, to be sent a moment later.
        if self.waiting || self.edit_pending || self.dictating() {
            return;
        }
        let mut text = self.input.read(cx).text().to_string();
        let files = self.files_waiting && !self.editing;
        if text.trim().is_empty() && !files {
            return;
        }
        // A shortcut sent as it is goes out as its text.
        if let Some(expansion) = crate::labs::current().quick_reply(text.trim())
            && text.trim().starts_with('/')
        {
            text = expansion.to_string();
        }
        let display = self.shown_mentions(&text, cx);
        let mentions = if self.editing {
            Default::default()
        } else {
            self.encode_mentions(&mut text, cx)
        };
        if files {
            cx.emit(InputAreaEvent::SendFiles(text, mentions, display));
            return;
        }
        let preview = self.take_link_preview(&text, cx).filter(|_| !self.editing);
        self.dismiss_mentions(cx);
        self.dismiss_emoji_names(cx);
        self.quick_matches.clear();
        self.input.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.stop_typing_internal(cx);
        cx.emit(InputAreaEvent::SendMessage(
            text,
            mentions,
            display,
            preview.map(Box::new),
        ));
    }

    /// Empty the field, once what was in it has been handed elsewhere.
    pub fn clear_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_dictation(window, cx);
        self.dismiss_mentions(cx);
        self.dismiss_emoji_names(cx);
        self.input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.follow_link(cx);
        self.stop_typing_internal(cx);
        cx.notify();
    }

    /// Toggle PTT recording
    fn toggle_recording(&mut self, cx: &mut Context<Self>) {
        if self.is_recording {
            cx.emit(InputAreaEvent::StopRecording);
        } else {
            cx.emit(InputAreaEvent::StartRecording);
        }
    }

    /// Abandon the recording without sending it.
    fn cancel_recording(&mut self, cx: &mut Context<Self>) {
        self.recording_started_at = None;
        self.levels.fill(0.);
        cx.emit(InputAreaEvent::CancelRecording);
    }

    /// Tell the composer the layout's slot height, so it stops guessing.
    pub fn set_layout(
        &mut self,
        height: gpui::Pixels,
        touch_target: gpui::Pixels,
        cx: &mut Context<Self>,
    ) {
        if self.height != Some(height) || self.touch_target != Some(touch_target) {
            self.height = Some(height);
            self.touch_target = Some(touch_target);
            cx.notify();
        }
    }

    /// How far up from the bottom of the window the box was last drawn, with
    /// what is under it. A reply or more lines make it taller than its slot.
    pub fn reaches(&self) -> gpui::Pixels {
        self.reaches.get()
    }

    pub fn set_recording(&mut self, is_recording: bool, cx: &mut Context<Self>) {
        if self.is_recording == is_recording {
            return;
        }
        self.is_recording = is_recording;
        self.recording_started_at = is_recording.then(Instant::now);
        if !is_recording {
            self.levels.fill(0.);
        }
        cx.notify();
    }

    /// The live input level, 0..=1.
    pub fn set_level(&mut self, level: f32, cx: &mut Context<Self>) {
        self.levels.rotate_left(1);
        self.levels[31] = level.clamp(0., 1.);
        cx.notify();
    }

    pub fn set_edit_state(&mut self, editing: bool, pending: bool, cx: &mut Context<Self>) {
        self.editing = editing;
        self.edit_pending = pending;
        self.follow_part(cx);
    }

    /// Hold what is typed instead of sending it: see [`Self::submit_input`].
    pub fn set_waiting(&mut self, waiting: bool) {
        self.waiting = waiting;
    }

    /// Whether files wait to be sent with this text, and whether one of them
    /// is open with this as its caption field.
    pub fn set_files_waiting(&mut self, waiting: bool, page: bool, cx: &mut Context<Self>) {
        if (self.files_waiting, self.caption_only) != (waiting, page) {
            self.files_waiting = waiting;
            self.caption_only = page;
            if page {
                self.emoji_open = false;
                self.attach_open = false;
            }
            self.follow_part(cx);
        }
    }

    /// Edit a message that says `original`.
    pub fn begin_edit(&mut self, original: &str, cx: &mut Context<Self>) {
        self.original = one_line(original);
        self.set_edit_state(true, false, cx);
    }

    pub fn set_reply(&mut self, reply: Option<(ReplyDraft, ReplyTarget)>, cx: &mut Context<Self>) {
        self.reply = reply;
        self.follow_part(cx);
    }

    fn clear_reply(&mut self, cx: &mut Context<Self>) {
        self.set_reply(None, cx);
        cx.emit(InputAreaEvent::CancelReply);
    }

    /// Bring out what is answered, edited or linked to, or send it back.
    fn follow_part(&mut self, cx: &mut Context<Self>) {
        let part = if self.editing {
            Some(reply_part::Part::Edit {
                original: self.original.clone(),
            })
        } else {
            self.reply
                .clone()
                .map(|(draft, target)| reply_part::Part::Reply(draft, target))
                .or_else(|| {
                    // A caption carries no card for a link in it.
                    (!self.files_waiting)
                        .then(|| self.link_part())
                        .flatten()
                        .map(reply_part::Part::Link)
                })
        };
        self.reveal.set(part.is_some());
        if part.is_some() {
            self.part = part;
        }
        cx.notify();
    }

    /// Leave nothing of another conversation on the way out.
    pub fn finish_motion(&mut self, cx: &mut Context<Self>) {
        self.reveal.finish();
        cx.notify();
    }

    /// What is waiting to be sent here: how many, and when the next goes.
    pub fn set_scheduled(&mut self, scheduled: Option<(usize, i64)>, cx: &mut Context<Self>) {
        if self.scheduled != scheduled {
            self.scheduled = scheduled;
            cx.notify();
        }
    }

    /// `m:ss` since recording started.
    fn recording_elapsed(&self) -> String {
        let secs = self
            .recording_started_at
            .map(|start| start.elapsed().as_secs())
            .unwrap_or(0);
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

impl Render for InputAreaView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = crate::i18n::Language::current();
        let placeholder = if self.dictating() {
            crate::tr!(VoiceTypingListening)
        } else if self.files_waiting && !self.editing {
            crate::tr!(AddACaption)
        } else {
            crate::tr!(TypeAMessage)
        };
        if self.language != language || self.placeholder != placeholder {
            self.language = language;
            self.placeholder = placeholder;
            self.input.update(cx, |input, cx| {
                input.set_placeholder(placeholder, window, cx)
            });
        }
        let is_recording = self.is_recording;
        // The composer draws itself into the slot the layout gave it. Owning
        // a height constant of its own is what used to clip it by 6px on
        // mobile, where the layout said 56 and this said 62.
        let metrics = cx.product().metrics;
        let height = self.height.unwrap_or_else(|| metrics.composer_height());
        let cell = metrics
            .composer_cell()
            .max(self.touch_target.unwrap_or(Pixels::ZERO));
        // What one line leaves around it, the outline being part of the
        // height. It stays while the field grows.
        let edge = ((height - cell.max(one_line_height(metrics))) * 0.5).max(metrics.space_xxs());
        let pad = edge - metrics.hairline();

        let position = self.reveal.sample(window, cx);
        if position == 0. && !self.reveal.is_out() {
            self.part = None;
        }
        // The caption field of an open picture stands alone.
        let position = if self.caption_only { 0. } else { position };
        let (slide, seen) = Reveal::frame(position);
        let round = metrics.composer_radius();
        // The part slides out from behind the box, and what is above both of
        // them moves up by as much.
        let part = self
            .part
            .clone()
            .filter(|_| !self.caption_only)
            .map(|part| {
                let slot = reply_part::Slot { height, cell, edge };
                let room = (height + metrics.reply_part_gap()) * slide;
                div().flex_shrink_0().relative().w_full().h(room).child(
                    self.render_part(&part, slot, metrics, cx)
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        // No further down than the box's round corners reach, or
                        // it would look out from under them.
                        .h(height.min(room + round))
                        .opacity(seen),
                )
            });
        let top = round + (metrics.reply_part_joint() - round) * slide;
        let corners = Corners {
            top_left: top,
            top_right: top,
            bottom_left: round,
            bottom_right: round,
        };
        let ring = self.keyboard_focus && self.input.read(cx).focus_handle(cx).is_focused(window);
        let surface = floating_surface(corners, cx)
            .debug_selector(|| "message-box".into())
            // A floor, not a ceiling: the layout's slot is what an empty
            // composer occupies, and the field grows the strip from there.
            .min_h(height)
            .justify_center()
            .p(pad)
            // Here and not around it: the surface keeps the pointer to itself.
            .capture_any_mouse_down(cx.listener(|view, _, _, cx| {
                view.focus_away = false;
                if std::mem::take(&mut view.keyboard_focus) {
                    cx.notify();
                }
            }))
            .children(
                self.scheduled
                    .filter(|_| !self.caption_only)
                    .map(|(count, next)| {
                        crate::app::scheduling::render_scheduled_strip(
                            count,
                            next,
                            cx.listener(|_, _, _, cx| cx.emit(InputAreaEvent::OpenScheduled)),
                            cx,
                        )
                    }),
            )
            .when(ring, |el| el.relative().child(focus_line(corners, cx)));
        let reaches = self.reaches.clone();
        let stack = div()
            .relative()
            .child(
                gpui::canvas(
                    move |bounds, window, _| {
                        reaches.set(window.viewport_size().height - bounds.top());
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(self.place.measure())
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w_full()
            .occlude()
            .when(
                self.mentions.visible() && !self.editing && !is_recording,
                |el| self.with_mention_picker(el, metrics, cx),
            )
            .when(self.emoji_names.visible() && !is_recording, |el| {
                self.with_emoji_names(el, metrics, cx)
            })
            .children(part);

        if is_recording {
            return stack
                .child(surface.child(self.render_recording(cell, metrics, cx)))
                .into_any_element();
        }
        let surface = surface
            .children(
                (!self.editing && !self.files_waiting)
                    .then(|| self.render_link_preview(cell, metrics, cx))
                    .flatten(),
            )
            .when(!self.quick_matches.is_empty(), |el| {
                let hover = cx.theme().secondary;
                let muted = cx.theme().muted_foreground;
                let primary = cx.theme().primary;
                el.child(
                    div().flex().flex_col().pb(metrics.space_sm()).children(
                        self.quick_matches
                            .iter()
                            .enumerate()
                            .map(|(index, (name, text))| {
                                let text_for_click = text.clone();
                                crate::motion::stagger_in(
                                    div()
                                        .id(("quick-reply", index))
                                        .flex()
                                        .gap(metrics.space_md())
                                        .px(metrics.space_md())
                                        .py(metrics.space_xs())
                                        .rounded(metrics.radius_md())
                                        .cursor_pointer()
                                        .hover(move |style| style.bg(hover))
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_color(primary)
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .child(format!(
                                                    "/{}",
                                                    name.trim_start_matches('/')
                                                )),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .text_color(muted)
                                                .child(text.clone()),
                                        )
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.use_quick_reply(
                                                text_for_click.clone(),
                                                window,
                                                cx,
                                            );
                                        })),
                                    gpui::ElementId::Name(format!("quick-reply-in-{index}").into()),
                                    index,
                                    metrics.space_xs(),
                                )
                            }),
                    ),
                )
            })
            .children(self.render_dictation(metrics, cx))
            .child(self.render_composer(cell, metrics, cx));
        // Over everything the box is made of. The panel takes twice this off
        // the window: once for the bar with the name, once for the box, which
        // a reply or more lines make taller.
        let bars = (height + self.reaches.get().max(height)) * 0.5;
        let picker = self
            .emoji_open
            .then(|| self.render_picker(bars, metrics, window, cx));
        stack.child(surface).children(picker).into_any_element()
    }
}

impl InputAreaView {
    /// Close the emoji and sticker panel, and forget what it offers from the
    /// chats of the account being left.
    pub fn forget_recent_media(&mut self, cx: &mut Context<Self>) {
        self.emoji_open = false;
        self.recent_media.clear();
        self.online = Default::default();
        self.picker_tab = PickerTab::Emoji;
        cx.notify();
    }

    /// The Escape path: true when the panel was open. Its favourites are read
    /// again the next time.
    pub fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.emoji_open {
            return false;
        }
        self.emoji_open = false;
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
        true
    }

    /// The stickers and GIFs the panel offers, newest first.
    pub fn set_recent_media(&mut self, media: Vec<PickerMedia>, cx: &mut Context<Self>) {
        self.recent_media = media;
        cx.notify();
    }

    /// The ordinary state: attach, field, emoji, and either record or send.
    fn render_composer(
        &self,
        control: gpui::Pixels,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let entity = cx.entity().clone();
        let record_entity = entity.clone();
        let paste_entity = entity.clone();
        let attach_entity = entity.clone();
        // Asked of the rope rather than of a copy of it. `text()` hands back
        // the document itself; `to_string` copied all of it, on every
        // keystroke, to answer whether the send button or the microphone
        // belongs here.
        let has_text = self
            .input
            .read(cx)
            .text()
            .chars()
            .any(|c| !c.is_whitespace());

        let dictating = self.dictating();

        let row = div()
            .key_context(if self.mentions.visible() {
                "MessageComposer MentionPicker"
            } else if self.emoji_names.visible() {
                "MessageComposer EmojiNames"
            } else {
                "MessageComposer"
            })
            .on_action(cx.listener(|view, action: &Enter, _, cx| {
                // A read-only field leaves its keys to whoever is around it.
                view.finish_dictation(cx);
                if !action.shift {
                    // The textarea propagates submission. Consume it here so
                    // GPUI cannot also insert the key's newline as text input.
                    cx.stop_propagation();
                } else {
                    cx.propagate();
                }
            }))
            .flex()
            // The tools stay on the last line while the field grows.
            .items_end()
            .children(
                (!self.caption_only)
                    .then(|| self.render_attach_menu(attach_entity, control, metrics, cx)),
            )
            .child(
                div()
                    .debug_selector(|| "composer-words".into())
                    .flex_1()
                    .min_w_0()
                    .min_h(control)
                    .flex()
                    .flex_col()
                    .justify_center()
                    // The field brings some of this space itself.
                    .pl((metrics.composer_words_start() - FIELD_SIZE.input_px()).max(Pixels::ZERO))
                    .pr((metrics.composer_words_end() - FIELD_SIZE.input_px()).max(Pixels::ZERO))
                    .py(((control - one_line_height(metrics)) * 0.5).max(Pixels::ZERO))
                    .child(
                        Textarea::new(&self.input)
                            .when(gpui::right_to_left(), |field| field.text_right())
                            .token(|token, _, cx| {
                                div()
                                    .text_color(cx.theme().primary)
                                    .child(token.token().label().clone())
                            })
                            .on_paste(move |item, _, cx| {
                                // GPUI's text fallback concatenates ExternalPaths. Consume
                                // the same snapshot that we pass to the attachment reader.
                                if !item.entries.iter().any(|e| {
                                    matches!(
                                        e,
                                        gpui::ClipboardEntry::ExternalPaths(_)
                                            | gpui::ClipboardEntry::Image(_)
                                    )
                                }) {
                                    return false;
                                }
                                if crate::platform::clipboard::reads_composer_paste() {
                                    paste_entity.update(cx, |_, cx| {
                                        cx.emit(InputAreaEvent::PasteMedia(item.clone()))
                                    });
                                }
                                true
                            })
                            .readonly(self.edit_pending || self.dictating())
                            .appearance(false)
                            .bordered(false)
                            .text_size(metrics.text_body())
                            .w_full(),
                    ),
            );
        if dictating {
            return row.child(self.render_dictation_controls(control, cx));
        }
        row.children((!self.caption_only).then(|| {
            tool(
                "emoji",
                Icon::new(ProductIcon::Smile),
                crate::tr!(EmojiGifsStickers),
                control,
            )
            .debug_selector(|| "composer-emoji".into())
            .disabled(self.edit_pending)
            .when(!self.edit_pending, |button| button.cursor_pointer())
            .on_click(cx.listener(|view, _, window, cx| {
                view.emoji_open = !view.emoji_open;
                if !view.emoji_open && view.picker_tab == PickerTab::Giphy {
                    view.online = Default::default();
                    view.emoji_search
                        .update(cx, |s, cx| s.set_value("", window, cx));
                }
                if view.emoji_open {
                    super::emoji_grid::reset_cursor();
                    if matches!(view.picker_tab, PickerTab::Emoji | PickerTab::Giphy) {
                        window.focus(&view.emoji_search.read(cx).focus_handle(cx), cx);
                    }
                    cx.emit(InputAreaEvent::PickerOpened);
                }
                cx.notify();
            }))
        }))
        .children(
            (!self.caption_only)
                .then(|| self.render_dictation_button(control, cx))
                .flatten(),
        )
        // Record or send, never both: which one is available follows
        // whether there is anything to send, the way every messaging
        // client behaves.
        .child(
            div()
                .debug_selector(|| "composer-main".into())
                .flex_shrink_0()
                .when(has_text && !self.editing && !self.files_waiting, |el| {
                    el.on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(|view, _, _, cx| view.schedule_text(cx)),
                    )
                })
                .child(if has_text || self.editing || self.files_waiting {
                    Button::new("send")
                        .debug_selector(|| "composer-send".into())
                        .accessibility_label(if self.editing {
                            crate::tr!(SaveEdit)
                        } else {
                            crate::tr!(Send)
                        })
                        .rounded_full()
                        .primary()
                        .tooltip(if self.editing {
                            crate::tr!(SaveEdit)
                        } else {
                            crate::tr!(Send)
                        })
                        .disabled(self.edit_pending || (self.editing && !has_text))
                        .w(control)
                        .h(control)
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            entity.update(cx, |view, cx| view.submit_input(window, cx));
                        })
                        .map(|button| CommandButton {
                            id: "send-press",
                            primary: true,
                            button,
                            icon: Icon::new(IconName::ArrowRight),
                            frame: control,
                            enabled: !self.edit_pending && (!self.editing || has_text),
                        })
                        .into_any_element()
                } else {
                    // Drawn disabled where nothing can come of pressing it, with
                    // the reason in the tooltip. A control that looks live and
                    // does nothing is the worse answer: the browser has no Opus
                    // encoder, and that is knowable before the microphone is ever
                    // asked for.
                    let can_record = self.can_record;
                    Button::new("ptt")
                        .accessibility_label(crate::tr!(RecordAVoiceMessage))
                        .rounded_full()
                        .ghost()
                        .disabled(!can_record || self.editing)
                        .tooltip(if can_record {
                            crate::tr!(RecordAVoiceMessage)
                        } else {
                            crate::tr!(VoiceMessagesCannotBeRecordedInThisBrowser)
                        })
                        .w(control)
                        .h(control)
                        .when(can_record, |button| {
                            button.cursor_pointer().on_click(move |_, _window, cx| {
                                record_entity.update(cx, |view, cx| view.toggle_recording(cx));
                            })
                        })
                        .map(|button| CommandButton {
                            id: "mic-press",
                            primary: false,
                            button,
                            icon: Icon::new(ProductIcon::Mic),
                            frame: control,
                            enabled: can_record,
                        })
                        .into_any_element()
                }),
        )
    }

    /// Choose when to send what is written. Reached from the paperclip's card,
    /// or with a right click on the send button.
    fn schedule_text(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().to_string();
        if !text.trim().is_empty() {
            cx.emit(InputAreaEvent::ScheduleText(text));
        }
    }

    /// Recording: elapsed time, a live level, and the two ways out.
    ///
    /// The old UI turned the microphone button red and said nothing else — no
    /// duration, no level, and no way to abandon a recording without sending
    /// it.
    /// The paperclip and the card it opens: one row per kind of thing to
    /// send, each with its own colour, the way the phone app draws them.
    fn select_attachment(
        &mut self,
        choice: AttachChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.attach_open = false;
        window.focus(&self.focus_handle(cx), cx);
        match choice {
            AttachChoice::Files(category) => cx.emit(InputAreaEvent::AttachFiles(category)),
            AttachChoice::Event(event) => cx.emit(event),
            AttachChoice::Schedule => self.schedule_text(cx),
        }
        cx.notify();
    }

    fn render_attach_menu(
        &self,
        entity: Entity<Self>,
        control: gpui::Pixels,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let mut rows: Vec<(ProductIcon, &'static str, gpui::Hsla, AttachChoice)> = vec![
            (
                ProductIcon::AttachDocument,
                if cfg!(target_family = "wasm") {
                    crate::tr!(Document)
                } else {
                    crate::tr!(DocumentApk)
                },
                theme.magenta,
                AttachChoice::Files(AttachmentCategory::Document),
            ),
            (
                ProductIcon::AttachPhotos,
                crate::tr!(PhotosAndVideos),
                theme.blue,
                AttachChoice::Files(AttachmentCategory::PhotosVideos),
            ),
            (
                ProductIcon::Film,
                crate::tr!(AttachGif),
                theme.blue.blend(theme.magenta.opacity(0.45)),
                AttachChoice::Files(AttachmentCategory::Gif),
            ),
            (
                ProductIcon::AttachCamera,
                crate::tr!(Camera),
                theme.red,
                AttachChoice::Event(InputAreaEvent::TakePhoto),
            ),
            (
                ProductIcon::AttachAudio,
                crate::tr!(AttachAudio),
                theme.yellow.blend(theme.red.opacity(0.45)),
                AttachChoice::Files(AttachmentCategory::Audio),
            ),
            (
                ProductIcon::AttachContact,
                crate::tr!(AttachContact),
                theme.cyan,
                AttachChoice::Event(InputAreaEvent::ShareContact),
            ),
            (
                ProductIcon::AttachPoll,
                crate::tr!(AttachPoll),
                theme.yellow,
                AttachChoice::Event(InputAreaEvent::CreatePoll),
            ),
            (
                ProductIcon::AttachSticker,
                crate::tr!(AttachSticker),
                theme.green,
                AttachChoice::Event(InputAreaEvent::CreateSticker),
            ),
        ];
        let written = self.input.read(cx).text();
        if written.chars().any(|c| !c.is_whitespace()) {
            rows.push((
                ProductIcon::CalendarClock,
                crate::tr!(ScheduleMessage),
                theme.muted_foreground,
                AttachChoice::Schedule,
            ));
        }
        let selected = self.attach_index;
        let keyboard_rows = rows.clone();
        let keyboard = entity.clone();
        let open = self.attach_open;
        let editing = self.editing;
        let trigger = tool(
            "attach",
            Icon::new(ProductIcon::Paperclip),
            crate::tr!(AttachAPhotoAVideoOrADocument),
            control,
        )
        .track_focus(&self.attach_focus)
        .tab_stop(!editing)
        .accessibility_label(crate::tr!(AttachAPhotoAVideoOrADocument))
        .disabled(editing)
        .when(!editing, |button| button.cursor_pointer())
        .debug_selector(|| "attach-trigger".into());
        let close_entity = entity.clone();
        let keys = move |event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut App| {
            let key = event.keystroke.key.as_str();
            if !matches!(key, "down" | "up" | "enter" | "space" | "escape") {
                return;
            }
            cx.stop_propagation();
            window.prevent_default();
            keyboard.update(cx, |view, cx| {
                if !view.attach_open {
                    if !view.editing && matches!(key, "enter" | "space" | "down") {
                        view.attach_open = true;
                        view.attach_index = 0;
                        window.focus(&view.attach_menu_focus, cx);
                        cx.notify();
                    }
                    return;
                }
                let count = keyboard_rows.len();
                match key {
                    "down" => view.attach_index = (view.attach_index + 1) % count,
                    "up" => view.attach_index = (view.attach_index + count - 1) % count,
                    "escape" => {
                        view.attach_open = false;
                        window.focus(&view.attach_focus, cx);
                    }
                    _ => view.select_attachment(
                        keyboard_rows[view.attach_index].3.clone(),
                        window,
                        cx,
                    ),
                }
                cx.notify();
            });
        };
        let menu_focus = self.attach_menu_focus.clone();
        div().capture_key_down(keys.clone()).child(
            gpui_component::popover::Popover::new("attach-menu")
                .anchor(gpui::Anchor::BottomLeft)
                .offset(metrics.space_md())
                .open(open && !editing)
                .on_open_change(move |open, _, cx| {
                    let open = *open;
                    close_entity.update(cx, |view, cx| {
                        view.attach_index = 0;
                        view.attach_open = open;
                        cx.notify();
                    });
                })
                .trigger(trigger)
                .p(metrics.space_sm())
                .rounded(metrics.radius_xl())
                .content(move |_, window, cx| {
                    if !menu_focus.is_focused(window) {
                        window.focus(&menu_focus, cx);
                    }
                    let hover = cx.theme().secondary;
                    let foreground = cx.theme().foreground;

                    div()
                        .track_focus(&menu_focus)
                        .capture_key_down(keys.clone())
                        .flex()
                        .flex_col()
                        .min_w(metrics.scaled(220.))
                        .children(rows.clone().into_iter().enumerate().map(
                            |(index, (icon, label, tint, choice))| {
                                let entity = entity.clone();
                                let row = div()
                                    .id(("attach-choice", index))
                                    .debug_selector(move || format!("attach-{index}"))
                                    .flex()
                                    .items_center()
                                    .gap(metrics.space_lg())
                                    .px(metrics.space_lg())
                                    .py(metrics.space_md())
                                    .rounded(metrics.radius_lg())
                                    .cursor_pointer()
                                    .when(index == selected, |row| row.bg(hover))
                                    .hover(move |style| style.bg(hover))
                                    .child(
                                        Icon::new(icon).size(metrics.scaled(22.)).text_color(tint),
                                    )
                                    .child(
                                        div()
                                            .text_size(metrics.text_body())
                                            .text_color(foreground)
                                            .child(label),
                                    )
                                    .on_click(move |_, window, cx| {
                                        entity.update(cx, |view, cx| {
                                            view.select_attachment(choice.clone(), window, cx)
                                        })
                                    });
                                crate::motion::stagger_in(
                                    row,
                                    gpui::ElementId::Name(format!("attach-row-{index}").into()),
                                    index,
                                    metrics.scaled(6.),
                                )
                            },
                        ))
                }),
        )
    }

    fn render_recording(
        &self,
        control: gpui::Pixels,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        use crate::components::voice_effects::VoiceEffect;
        let chosen = crate::labs::current().voice_effect;
        let entity = cx.entity();
        let cancel = entity.clone();
        let send = entity.clone();
        let ink = cx.theme().foreground;
        let fx_open = self.voice_fx_open;
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_sm())
            .when(fx_open, |el| {
                el.child(
                    div().flex().flex_wrap().gap(metrics.space_xs()).children(
                        VoiceEffect::ALL
                            .into_iter()
                            .enumerate()
                            .map(|(index, effect)| {
                                let active = effect == chosen;
                                Button::new(("voice-effect", index))
                                    .ghost()
                                    .small()
                                    .label(effect.label())
                                    .accessibility_label(effect.label())
                                    .toggled(active)
                                    .rounded(metrics.radius_md())
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        if crate::labs::update(move |labs| {
                                            labs.voice_effect = effect
                                        })
                                        .is_err()
                                        {
                                            log::warn!(
                                                "Voice effect changed for this session only"
                                            );
                                        }
                                        cx.notify();
                                    }))
                            }),
                    ),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        tool(
                            "cancel-recording",
                            Icon::new(ProductIcon::Trash),
                            crate::tr!(DiscardRecording),
                            control,
                        )
                        .text_color(cx.theme().danger)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cancel.update(cx, |view, cx| view.cancel_recording(cx))
                        }),
                    )
                    .child(
                        div()
                            .ml(metrics.composer_words_start())
                            .mr(metrics.space_md())
                            .size(metrics.space_md())
                            .rounded_full()
                            .bg(cx.theme().danger)
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .font_features(parts::tabular())
                            .text_color(ink)
                            .flex_shrink_0()
                            .child(self.recording_elapsed()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(metrics.space_md())
                            .child(render_level(self.levels, metrics, cx)),
                    )
                    .child(
                        tool(
                            "voice-changer",
                            Icon::new(IconName::Settings2),
                            crate::tr!(VoiceChanger),
                            control,
                        )
                        .cursor_pointer()
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.voice_fx_open = !view.voice_fx_open;
                            cx.notify();
                        })),
                    )
                    .child(
                        tool(
                            "send-recording",
                            Icon::new(IconName::ArrowRight),
                            crate::tr!(SendVoiceMessage),
                            control,
                        )
                        .primary()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            send.update(cx, |view, cx| view.toggle_recording(cx))
                        }),
                    ),
            )
    }
}

fn render_level(levels: [f32; 32], metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    let full = metrics.waveform_height();
    let palette = cx.product().palette;
    let colours = [palette.ring, palette.success, palette.primary];
    div()
        .w_full()
        .h(full)
        .flex()
        .items_center()
        .gap(metrics.waveform_bar_gap())
        .children(levels.into_iter().enumerate().map(move |(i, level)| {
            div()
                .flex_1()
                .min_w_0()
                .h((full * level.sqrt()).max(metrics.bar_thin()))
                .rounded_full()
                .bg(cx.product().hsla(if i < 16 {
                    colours[0].mix(colours[1], i as f32 / 16.)
                } else {
                    colours[1].mix(colours[2], (i - 16) as f32 / 15.)
                }))
        }))
}

fn position_at(text: &str, byte_offset: usize) -> gpui_component::input::Position {
    let clamped = byte_offset.min(text.len());
    let before = if text.is_char_boundary(clamped) {
        &text[..clamped]
    } else {
        text
    };
    let line = before.bytes().filter(|b| *b == b'\n').count();
    let column = before.rsplit('\n').next().unwrap_or("").chars().count();
    gpui_component::input::Position::new(line as u32, column as u32)
}

/// The size of the field's own padding.
const FIELD_SIZE: gpui_component::Size = gpui_component::Size::Medium;

/// The field while it holds one line: the line and its own padding, neither
/// of which follows the density.
fn one_line_height(metrics: Metrics) -> Pixels {
    metrics.scaled(20.) + FIELD_SIZE.input_py() * 2.
}

/// A message as one line of plain words.
fn one_line(text: &str) -> gpui::SharedString {
    crate::app::single_line(&velo_core::plain_message_text(text)).into()
}

/// A round tool of the message box, its glyph half of the cell it stands in.
fn tool(id: &'static str, icon: Icon, label: &'static str, cell: Pixels) -> Button {
    Button::new(id)
        .ghost()
        .size(cell)
        .p_0()
        .rounded_full()
        .accessibility_label(label)
        .tooltip(label)
        .child(icon.size(cell * 0.5))
}

/// The accent line around the box, over its outline.
fn focus_line(corners: Corners<Pixels>, cx: &App) -> gpui::Div {
    let metrics = cx.product().metrics;
    div()
        .debug_selector(|| "composer-focus-line".into())
        .absolute()
        .inset(-metrics.hairline())
        .rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_bl(corners.bottom_left)
        .rounded_br(corners.bottom_right)
        .border(metrics.composer_focus_line())
        .border_color(cx.theme().primary)
}

#[cfg(test)]
mod look_tests;

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, sync::Arc};

    use gpui::{
        AppContext as _, ClipboardItem, Entity, Image, ImageFormat, IntoElement, Keystroke,
        ParentElement, Render, Styled as _, Subscription, Window, div, px, size,
    };

    use super::{InputAreaEvent, InputAreaView, ReplyDraft};
    use crate::platform::picker::AttachmentCategory;

    pub(super) struct ComposerHarness {
        input: Entity<InputAreaView>,
        /// The width of the box in place of the window's.
        width: Option<gpui::Pixels>,
    }

    pub(super) struct ComposerFixture {
        pub(super) cx: gpui::HeadlessAppContext,
        pub(super) window: gpui::WindowHandle<ComposerHarness>,
        pub(super) input: Entity<InputAreaView>,
        paste_requests: Rc<RefCell<usize>>,
        _events: Subscription,
    }

    impl ComposerHarness {
        fn new(window: &mut Window, cx: &mut gpui::Context<Self>) -> Self {
            let input = cx.new(|cx| InputAreaView::new(window, cx));
            Self { input, width: None }
        }
    }

    impl Render for ComposerHarness {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let frame = div().h_full().child(self.input.clone());
            match self.width {
                Some(width) => frame.w(width),
                None => frame.w_full(),
            }
        }
    }

    #[test]
    fn reply_drafts_keep_self_identity_separate_from_contact_names() {
        use crate::i18n::Language;
        let mut draft = ReplyDraft {
            message_id: "synthetic".into(),
            sender: "1@s.whatsapp.net".into(),
            sender_name: "Account owner".into(),
            sender_is_self: true,
            preview: String::new(),
            kind: None,
            from_chat: None,
        };
        assert_eq!(draft.sender_label(Language::Portuguese), "Você");
        assert_eq!(draft.sender_label(Language::English), "You");
        let quote: velo_core::QuotedMessage = draft.clone().into();
        assert_eq!(quote.sender_name, "Account owner");
        draft.sender_is_self = false;
        draft.sender_name = "Você".into();
        assert_eq!(draft.sender_label(Language::English), "Você");
    }

    pub(super) fn setup() -> ComposerFixture {
        let mut cx = gpui::HeadlessAppContext::with_asset_source(
            Arc::new(gpui_wgpu::CosmicTextSystem::new("DejaVu Sans")),
            Arc::new(crate::assets::Assets),
        );
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
            crate::app::init_app_bindings(cx);
        });
        let window = cx
            .open_window(size(px(640.), px(120.)), |window, cx| {
                cx.new(|cx| ComposerHarness::new(window, cx))
            })
            .unwrap();
        cx.run_until_parked();
        let input = window
            .update(&mut cx, |harness, _, _| harness.input.clone())
            .unwrap();
        let paste_requests = Rc::new(RefCell::new(0));
        let observed = paste_requests.clone();
        let events = cx.update(|cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if matches!(event, InputAreaEvent::PasteMedia(_)) {
                    *observed.borrow_mut() += 1;
                }
            })
        });
        cx.update_window(*window, |_, window, cx| {
            input.read(cx).focus_handle(cx).focus(window, cx);
        })
        .unwrap();
        cx.run_until_parked();
        ComposerFixture {
            cx,
            window,
            input,
            paste_requests,
            _events: events,
        }
    }

    /// #118: what a long draft costs while the window is made narrower and
    /// wider, and right after a letter is typed into it. Run it in release:
    /// `cargo test --release -p velo-gui -- --ignored --nocapture draft_resize_cost`
    #[test]
    #[ignore = "a measurement, not an assertion"]
    fn draft_resize_cost() {
        const HINDI: &str = "आज की बैठक शाम पाँच बजे है। कृपया फ़ाइल पढ़ें और अपने सुझाव लिखें। कल फिर मिलेंगे!";
        const MIXED: &str = "आज की बैठक शाम पाँच बजे है। 👩🏽‍💻 कृपया Project Velo की फ़ाइल पढ़ें और अपने सुझाव लिखें। कल फिर मिलेंगे! 🇮🇳";
        const LATIN: &str = "The meeting is at five this evening. Please read the Project Velo file and write down your suggestions. See you!";
        const LATIN_EMOJI: &str = "The meeting is at five this evening. 👩🏽‍💻 Please read the Project Velo file and write your suggestions. See you! 🇮🇳";
        for (name, sample) in [
            ("latin", LATIN),
            ("latin and emoji", LATIN_EMOJI),
            ("hindi", HINDI),
            ("hindi, latin, emoji", MIXED),
        ] {
            for copies in [1usize, 40] {
                let ComposerFixture {
                    mut cx,
                    window,
                    input,
                    ..
                } = setup();
                let draft = vec![sample; copies].join(" ");
                cx.update_window(*window, |_, window, cx| {
                    input.update(cx, |view, cx| view.swap_text(&draft, window, cx));
                })
                .unwrap();
                let mut draw = |width: f32| {
                    window
                        .update(&mut cx, |harness, _, cx| {
                            harness.width = Some(px(width));
                            cx.notify();
                        })
                        .unwrap();
                    let started = wacore::time::Instant::now();
                    cx.update_window(*window, |_, window, cx| window.draw(cx).clear(cx))
                        .unwrap();
                    started.elapsed().as_secs_f64() * 1000.
                };
                // Warmed up, then ten times narrower and wider, 8 px a step.
                draw(640.);
                let steps = (0..10)
                    .flat_map(|_| (0..20).chain((0..20).rev()))
                    .map(|step| 640. - step as f32 * 8.);
                let mut times: Vec<f64> = steps.map(&mut draw).collect();
                times.sort_by(f64::total_cmp);
                let mut typed: Vec<f64> = (0..20)
                    .map(|_| {
                        let started = wacore::time::Instant::now();
                        cx.update_window(*window, |_, window, cx| {
                            window.dispatch_keystroke(Keystroke::parse("a").unwrap(), cx);
                            window.draw(cx).clear(cx);
                        })
                        .unwrap();
                        started.elapsed().as_secs_f64() * 1000.
                    })
                    .collect();
                typed.sort_by(f64::total_cmp);
                println!(
                    "{name}, {copies} copies, {} bytes: a resize step {:.2} ms median, {:.2} ms p95; a letter {:.2} ms median",
                    draft.len(),
                    times[times.len() / 2],
                    times[times.len() * 95 / 100],
                    typed[typed.len() / 2],
                );
            }
        }
    }

    fn paste_shortcut() -> Keystroke {
        Keystroke::parse(if cfg!(target_os = "macos") {
            "cmd-v"
        } else {
            "ctrl-v"
        })
        .unwrap()
    }

    fn paste(cx: &mut gpui::HeadlessAppContext, window: &gpui::WindowHandle<ComposerHarness>) {
        cx.update_window((*window).into(), |_, window, cx| {
            window.dispatch_keystroke(paste_shortcut(), cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    pub(super) struct VisualComposerFixture {
        pub(super) input: Entity<InputAreaView>,
        pub(super) cx: gpui::VisualTestContext,
        attachment_categories: Rc<RefCell<Vec<AttachmentCategory>>>,
        pub(super) _events: Subscription,
    }

    pub(super) fn visual_setup(cx: &mut gpui::TestAppContext) -> VisualComposerFixture {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let mut input_entity = None;
        let window = cx.open_window(size(px(640.), px(120.)), |window, cx| {
            let input = cx.new(|cx| InputAreaView::new(window, cx));
            input_entity = Some(input.clone());
            ComposerHarness { input, width: None }
        });
        let input = input_entity.expect("composer input should be created");
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        let attachment_categories = Rc::new(RefCell::new(Vec::new()));
        let observed = attachment_categories.clone();
        let events = cx.update(|_window, cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if let InputAreaEvent::AttachFiles(category) = event {
                    observed.borrow_mut().push(*category);
                }
            })
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        VisualComposerFixture {
            input,
            cx,
            attachment_categories,
            _events: events,
        }
    }

    #[test]
    fn enter_accepts_the_highlighted_mention_before_sending() {
        let ComposerFixture {
            mut cx,
            window,
            input,
            ..
        } = setup();
        let sent = Rc::new(RefCell::new(Vec::new()));
        let observed = sent.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if let InputAreaEvent::SendMessage(_, _, display, _) = event {
                    observed.borrow_mut().push(display.text.clone());
                }
            })
        });
        let roster = velo_core::GroupRoster {
            jid: "123@g.us".into(),
            members: vec![velo_core::GroupMember {
                jid: "42@lid".into(),
                name: Some("Heet".into()),
                phone: None,
                is_self: false,
                is_admin: false,
            }],
            posting_known: true,
            posting_blocked: None,
            details: None,
        };
        for (keys, expected) in [
            (vec!["enter"], "@Heet "),
            (vec!["down", "enter"], "@all "),
            (vec!["down", "up", "enter"], "@Heet "),
            (vec!["tab"], "@Heet "),
            (vec!["down", "tab"], "@all "),
        ] {
            cx.update_window(*window, |_, window, cx| {
                input.update(cx, |view, cx| {
                    view.set_mention_group(Some(&roster.jid), Some(&roster), cx);
                    view.input.update(cx, |field, cx| {
                        field.set_value("@", window, cx);
                        field.set_cursor_position(
                            gpui_component::input::Position::new(0, 1),
                            window,
                            cx,
                        );
                    });
                    view.refresh_mentions(cx);
                });
            })
            .unwrap();
            cx.run_until_parked();
            for key in keys {
                cx.update_window(*window, |_, window, cx| {
                    window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                })
                .unwrap();
                cx.run_until_parked();
            }
            assert!(sent.borrow().is_empty());
            cx.update(|cx| {
                let view = input.read(cx);
                assert!(!view.mentions.visible());
                let field = view.input.read(cx);
                assert_eq!(field.text().to_string(), expected);
                assert_eq!(field.cursor(), expected.len());
                assert_eq!(field.tokens().len(), 1);
            });
            cx.update_window(*window, |_, window, cx| {
                window.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
            })
            .unwrap();
            cx.run_until_parked();
            assert_eq!(&*sent.borrow(), &[expected]);
            sent.borrow_mut().clear();
        }
    }

    #[test]
    fn an_emoji_is_typed_by_its_name() {
        let ComposerFixture {
            mut cx,
            window,
            input,
            ..
        } = setup();
        let sent = Rc::new(RefCell::new(Vec::new()));
        let observed = sent.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if let InputAreaEvent::SendMessage(text, ..) = event {
                    observed.borrow_mut().push(text.clone());
                }
            })
        });
        let last = |text: &str| crate::components::emoji_grid::by_name(text, 24).len() - 1;
        let glyph = |text: &str, at: usize| {
            let found = crate::components::emoji_grid::by_name(text, 24);
            crate::components::emoji_grid::glyph_at(found[at]).unwrap()
        };
        assert!(last("laugh") > 2);
        for (text, keys, expected) in [
            (
                "é 😀 :laugh",
                vec!["tab"],
                format!("é 😀 {}", glyph("laugh", 0)),
            ),
            (":laugh", vec!["enter"], glyph("laugh", 0).to_owned()),
            (":laugh", vec!["right", "tab"], glyph("laugh", 1).to_owned()),
            (
                ":laugh",
                vec!["left", "tab"],
                glyph("laugh", last("laugh")).to_owned(),
            ),
            (
                ":laugh",
                vec!["right", "left", "tab"],
                glyph("laugh", 0).to_owned(),
            ),
        ] {
            cx.update_window(*window, |_, window, cx| {
                input.update(cx, |view, cx| {
                    view.swap_text(text, window, cx);
                    assert!(view.emoji_names.visible());
                });
            })
            .unwrap();
            cx.run_until_parked();
            for key in keys {
                cx.update_window(*window, |_, window, cx| {
                    window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                })
                .unwrap();
                cx.run_until_parked();
            }
            assert!(sent.borrow().is_empty());
            cx.update(|cx| {
                let view = input.read(cx);
                assert!(!view.emoji_names.visible());
                let field = view.input.read(cx);
                assert_eq!(field.text().to_string(), expected);
                assert_eq!(field.cursor(), expected.len());
            });
            cx.update_window(*window, |_, window, cx| {
                window.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
            })
            .unwrap();
            cx.run_until_parked();
            assert_eq!(&*sent.borrow(), &[expected]);
            sent.borrow_mut().clear();
        }
        // Escape leaves the words alone, and Enter then sends them.
        cx.update_window(*window, |_, window, cx| {
            input.update(cx, |view, cx| {
                view.swap_text(":laugh", window, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        for key in ["escape", "enter"] {
            cx.update_window(*window, |_, window, cx| {
                window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        assert_eq!(&*sent.borrow(), &[":laugh"]);
    }

    #[test]
    fn undo_and_redo_restore_the_multiline_draft_and_selection() {
        let ComposerFixture {
            mut cx,
            window,
            input,
            ..
        } = setup();
        let prefix = "📌 Meet ";
        let before = "on Monday\nat noon";
        let after = "on Friday\nat five thirty";
        let draft = format!("{prefix}{before} outside.");
        let edited = format!("{prefix}{after} outside.");
        let selection = prefix.len()..prefix.len() + before.len();
        let caret = prefix.len() + after.len();
        cx.update_window(*window, |_, window, cx| {
            input.update(cx, |view, cx| {
                view.input.update(cx, |field, cx| {
                    field.set_value(draft.clone(), window, cx);
                    field.set_selected_range(selection.clone(), cx);
                    field.replace(after, window, cx);
                });
            });
        })
        .unwrap();
        cx.run_until_parked();

        #[cfg(target_os = "macos")]
        let (undo, redos) = ("cmd-z", ["cmd-shift-z"]);
        #[cfg(not(target_os = "macos"))]
        let (undo, redos) = ("ctrl-z", ["ctrl-shift-z", "ctrl-y"]);
        for redo in redos {
            for (key, expected, range) in [
                (undo, &draft, selection.clone()),
                (redo, &edited, caret..caret),
            ] {
                cx.update_window(*window, |_, window, cx| {
                    window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                })
                .unwrap();
                cx.run_until_parked();
                cx.update(|cx| {
                    let field = input.read(cx).input.read(cx);
                    assert_eq!(field.text().to_string(), *expected, "{key}");
                    assert_eq!(field.selected_range(), range, "{key}");
                });
            }
        }
    }

    #[test]
    fn modified_enter_inserts_newlines_without_sending_and_plain_enter_sends_once() {
        let ComposerFixture {
            mut cx,
            window,
            input,
            ..
        } = setup();
        let sent = Rc::new(RefCell::new(Vec::new()));
        let observed = sent.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if let InputAreaEvent::SendMessage(text, ..) = event {
                    observed.borrow_mut().push(text.clone());
                }
            })
        });
        cx.update_window(*window, |_, window, cx| {
            input.update(cx, |view, cx| {
                view.input.update(cx, |field, cx| {
                    field.set_value("hello", window, cx);
                    field.set_cursor_position(
                        gpui_component::input::Position::new(0, 5),
                        window,
                        cx,
                    );
                })
            });
        })
        .unwrap();
        for key in ["ctrl-enter", "shift-enter"] {
            cx.update_window(*window, |_, window, cx| {
                window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
            })
            .unwrap();
            cx.run_until_parked();
            assert!(sent.borrow().is_empty(), "{key} submitted the message");
        }
        cx.update(|cx| {
            assert_eq!(
                input.read(cx).input.read(cx).text().to_string(),
                "hello\n\n"
            )
        });
        cx.update_window(*window, |_, window, cx| {
            window.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(&*sent.borrow(), &["hello\n\n"]);
        cx.update(|cx| assert!(input.read(cx).input.read(cx).text().to_string().is_empty()));
    }

    #[test]
    fn secondary_confirmation_still_submits_without_a_newline() {
        let ComposerFixture {
            mut cx,
            window,
            input,
            ..
        } = setup();
        let sent = Rc::new(RefCell::new(Vec::new()));
        let observed = sent.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if let InputAreaEvent::SendMessage(text, ..) = event {
                    observed.borrow_mut().push(text.clone());
                }
            })
        });
        cx.update_window(*window, |_, window, cx| {
            input.update(cx, |view, cx| {
                view.swap_text("command send", window, cx);
            });
            if cfg!(target_os = "macos") {
                window.dispatch_keystroke(Keystroke::parse("cmd-enter").unwrap(), cx);
            } else {
                window.dispatch_action(
                    Box::new(gpui_component::input::Enter {
                        secondary: true,
                        shift: false,
                    }),
                    cx,
                );
            }
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(&*sent.borrow(), &["command send"]);
    }

    #[test]
    fn focused_composer_requests_a_clipboard_media_read() {
        let ComposerFixture {
            mut cx,
            window,
            paste_requests,
            _events,
            ..
        } = setup();
        let bytes = vec![1, 2, 3, 4];
        cx.update(|cx| {
            cx.write_to_clipboard(ClipboardItem::new_image(&Image {
                format: ImageFormat::Png,
                bytes: bytes.clone(),
                id: 0,
            }));
        });

        paste(&mut cx, &window);

        // The full app fixture checks the actual clipboard bytes. This
        // isolated composer requests the parent to read only after it has
        // reserved a slot, never reading paths here before that decision.
        assert_eq!(*paste_requests.borrow(), 1);
    }

    #[test]
    fn focused_composer_still_pastes_text_once() {
        let ComposerFixture {
            mut cx,
            window,
            input,
            paste_requests,
            _events,
            ..
        } = setup();
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("hello".into())));

        paste(&mut cx, &window);

        cx.update(|cx| assert_eq!(input.read(cx).input.read(cx).text(), "hello"));
        assert_eq!(*paste_requests.borrow(), 0);
    }

    #[test]
    fn file_paste_never_inserts_paths_or_overwrites_a_text_draft() {
        let ComposerFixture {
            mut cx,
            window,
            input,
            paste_requests,
            _events,
            ..
        } = setup();
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("draft.txt".into())));
        paste(&mut cx, &window);
        for mixed in [false, true] {
            let paths = vec![
                std::path::PathBuf::from("ProbeA.txt"),
                std::path::PathBuf::from("ProbeB.txt"),
            ];
            let mut item = ClipboardItem {
                entries: vec![gpui::ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
                    paths.into_iter().collect(),
                ))],
            };
            if mixed {
                item.entries
                    .extend(ClipboardItem::new_string("clipboard label".into()).entries);
            }
            cx.update(|cx| cx.write_to_clipboard(item));
            paste(&mut cx, &window);
            cx.update(|cx| assert_eq!(input.read(cx).input.read(cx).text(), "draft.txt"));
        }
        assert_eq!(*paste_requests.borrow(), 2);
    }

    #[gpui::test]
    fn giphy_search_limits_input_and_resets_on_account_change(test_cx: &mut gpui::TestAppContext) {
        use gpui::Focusable as _;
        let VisualComposerFixture {
            mut cx,
            input,
            _events,
            ..
        } = visual_setup(test_cx);
        cx.update(|window, cx| {
            input.update(cx, |view, cx| {
                view.emoji_open = true;
                view.picker_tab = super::PickerTab::Giphy;
                view.emoji_search
                    .update(cx, |s, cx| s.set_value("a".repeat(51), window, cx));
                window.focus(&view.emoji_search.read(cx).focus_handle(cx), cx);
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.update(|_, cx| {
            input.update(cx, |view, cx| {
                assert_eq!(view.online.notice, Some(crate::tr!(GiphyLength)));
                assert!(view.online.task.is_none());
                assert_eq!(view.input.read(cx).text(), "");
                view.forget_recent_media(cx);
                assert!(view.online.notice.is_none());
                assert!(!view.emoji_open);
                assert!(view.picker_tab == super::PickerTab::Emoji);
            })
        });
    }

    #[gpui::test]
    fn emoji_grid_keyboard_inserts_a_mood_without_sending(test_cx: &mut gpui::TestAppContext) {
        use gpui::Focusable as _;
        let VisualComposerFixture {
            mut cx,
            input,
            _events,
            ..
        } = visual_setup(test_cx);
        cx.update(|window, cx| {
            input.update(cx, |view, cx| {
                view.emoji_open = true;
                view.emoji_search
                    .update(cx, |field, cx| field.set_value("khush", window, cx));
                window.focus(&view.emoji_search.read(cx).focus_handle(cx), cx);
                cx.notify();
            });
        });
        cx.run_until_parked();
        for key in ["down", "right", "enter"] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
        }
        cx.read(|cx| assert_eq!(input.read(cx).input.read(cx).text(), "😊"));
    }

    #[gpui::test]
    fn attachment_menu_works_by_keyboard(test_cx: &mut gpui::TestAppContext) {
        let VisualComposerFixture {
            mut cx,
            input,
            attachment_categories,
            _events,
        } = visual_setup(test_cx);
        cx.update(|window, cx| {
            window.focus(&input.read(cx).attach_focus.clone(), cx);
            window.draw(cx).clear(cx);
        });
        for key in ["enter", "down", "enter"] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            cx.read(|cx| {
                if key == "down" {
                    assert!(input.read(cx).attach_open);
                    assert_eq!(input.read(cx).attach_index, 1);
                }
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert_eq!(
            *attachment_categories.borrow(),
            [AttachmentCategory::PhotosVideos]
        );
    }

    #[gpui::test]
    fn the_field_keeps_its_width_when_typing_starts(test_cx: &mut gpui::TestAppContext) {
        let VisualComposerFixture {
            mut cx,
            input,
            _events,
            ..
        } = visual_setup(test_cx);
        let [empty, typed] = ["", "See you at four"].map(|text| {
            cx.update(|window, cx| {
                input.update(cx, |view, cx| {
                    view.swap_text(text, window, cx);
                    cx.notify();
                });
            });
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.debug_bounds("composer-words")
                .expect("the field should be rendered")
                .size
                .width
        });
        assert_eq!(empty, typed);
    }

    #[gpui::test]
    fn attachment_menu_stays_silent_until_a_category_is_confirmed(
        test_cx: &mut gpui::TestAppContext,
    ) {
        let VisualComposerFixture {
            mut cx,
            attachment_categories,
            _events,
            ..
        } = visual_setup(test_cx);

        let attach = cx
            .debug_bounds("attach-trigger")
            .expect("attachment button should be rendered");
        cx.simulate_click(attach.center(), gpui::Modifiers::default());
        cx.run_until_parked();

        assert!(
            attachment_categories.borrow().is_empty(),
            "opening the category menu must not emit an attachment event"
        );

        // A row of the card sends its category; Document is first, the
        // way the phone app lists them.
        let document = cx
            .debug_bounds("attach-0")
            .expect("the card should list Document first");
        cx.simulate_click(document.center(), gpui::Modifiers::default());
        cx.run_until_parked();

        assert_eq!(
            attachment_categories.borrow().as_slice(),
            [AttachmentCategory::Document]
        );

        cx.simulate_click(attach.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        let photos = cx
            .debug_bounds("attach-1")
            .expect("the card should list Photos & videos second");
        cx.simulate_click(photos.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(
            attachment_categories.borrow().as_slice(),
            [
                AttachmentCategory::Document,
                AttachmentCategory::PhotosVideos
            ]
        );

        cx.simulate_click(attach.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        let gif = cx
            .debug_bounds("attach-2")
            .expect("the card should list GIF after photos");
        cx.simulate_click(gif.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(
            attachment_categories.borrow().as_slice(),
            [
                AttachmentCategory::Document,
                AttachmentCategory::PhotosVideos,
                AttachmentCategory::Gif
            ]
        );
    }

    #[gpui::test]
    fn switching_the_draft_closes_the_picker_and_keeps_the_mention(
        test_cx: &mut gpui::TestAppContext,
    ) {
        let VisualComposerFixture {
            mut cx,
            input,
            _events,
            ..
        } = visual_setup(test_cx);
        let roster = velo_core::GroupRoster {
            jid: "123@g.us".into(),
            members: vec![velo_core::GroupMember {
                jid: "559900000002@s.whatsapp.net".into(),
                name: Some("Ana Silva".into()),
                phone: None,
                is_admin: false,
                is_self: false,
            }],
            posting_known: true,
            posting_blocked: None,
            details: None,
        };
        cx.update(|window, cx| {
            input.update(cx, |view, cx| {
                view.set_mention_group(Some(&roster.jid), Some(&roster), cx);
                view.swap_text("hi @Ana Si", window, cx);
                assert!(view.mentions.visible(), "a surname is still the same name");
                view.accept_mention(window, cx);
                assert!(!view.mentions.visible());
                let draft = view.swap_content("hello".into(), window, cx);
                assert_eq!(draft.text(), "hi @Ana Silva ");
                view.swap_content(draft, window, cx);
                let mut text = "hi @Ana Silva ".to_owned();
                let mentions = view.encode_mentions(&mut text, cx);
                assert_eq!(text, "hi @559900000002 ");
                assert_eq!(mentions.members, ["559900000002@s.whatsapp.net"]);
            });
        });
    }
}
