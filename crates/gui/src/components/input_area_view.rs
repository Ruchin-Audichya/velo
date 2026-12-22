//! Isolated input area component with its own Entity and render cycle.
//!
//! This component is designed for performance: when the user types,
//! only this component re-renders, NOT the parent app.

use crate::theme::liquid_glass::{self, Surface};
use std::time::Duration;

use wacore::time::Instant;

use gpui::{
    App, Entity, EntityInputHandler as _, EventEmitter, Focusable as _, Task, WeakEntity, Window,
    div, prelude::*,
};
use gpui_component::{
    ActiveTheme, Disableable as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants},
    input::{Enter, Input, InputEvent, InputState, Textarea, TextareaState},
};

use crate::components::{
    Avatar, ProductIcon,
    command_button::CommandButton,
    mentions::{MentionCandidate, matching_members, mention_query, rewrite_chosen},
    parts,
};
use crate::platform::picker::AttachmentCategory;
use crate::theme::{ActiveProductTheme as _, Metrics};
use gpui::AnimationExt as _;

/// Events emitted by the input area to communicate with the parent app.
#[derive(Clone, Debug)]
pub enum InputAreaEvent {
    /// User wants to send the current message
    SendMessage {
        text: String,
        mentions: Vec<String>,
    },
    /// User picked an attachment category from the composer menu.
    ///
    /// Which conversation is the app's to know, and the files are chosen
    /// after the press — a dialog the composer neither owns nor waits for.
    AttachFiles(AttachmentCategory),
    /// Write a poll for the open chat.
    CreatePoll,
    /// Share one of your contacts as a card.
    ShareContact,
    /// Take a photo with the camera and send it.
    TakePhoto,
    /// Add sticker packs from a file or a link.
    ImportStickers,
    /// Choose a time to send this text instead of sending it now.
    ScheduleText(String),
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
    /// The emoji panel opened: the app hands it the stickers and GIFs it has.
    PickerOpened,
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
    /// Who sent it, or the chat: what the panel's search matches.
    pub label: String,
    pub image: std::sync::Arc<gpui::Image>,
    /// Set for one of Velo's own stickers: its name in the built-in packs.
    pub builtin: Option<String>,
}

/// What a row of the attachment card does when pressed.
#[derive(Clone)]
enum AttachChoice {
    Files(AttachmentCategory),
    Event(InputAreaEvent),
}

/// Which page of the emoji panel is showing.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum PickerTab {
    #[default]
    Emoji,
    Stickers,
    Gifs,
}

impl PickerTab {
    fn key(self) -> &'static str {
        match self {
            Self::Emoji => "emoji",
            Self::Stickers => "stickers",
            Self::Gifs => "gifs",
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
    /// Whether the attachment card is open.
    attach_open: bool,
    attach_index: usize,
    attach_focus: gpui::FocusHandle,
    attach_menu_focus: gpui::FocusHandle,
    /// Quick replies matching the `/word` being typed.
    quick_matches: Vec<(String, String)>,
    emoji_search: Entity<InputState>,
    picker_tab: PickerTab,
    recent_media: Vec<PickerMedia>,
    /// Which sticker shelf is showing: a built-in pack, or `None` for the
    /// ones from your chats.
    sticker_pack: Option<gpui::SharedString>,
    language: crate::i18n::Language,
    /// Whether PTT recording is active
    is_recording: bool,
    editing: bool,
    edit_pending: bool,
    /// When the current recording started, for the elapsed counter.
    recording_started_at: Option<Instant>,
    /// Last 3.2 seconds of measured microphone levels at 10 Hz.
    levels: [f32; 32],
    /// The message being replied to, if any.
    reply: Option<ReplyDraft>,
    /// The slot height the layout allotted. `None` before the first layout
    /// pass, where the metrics' default is the right answer.
    height: Option<gpui::Pixels>,
    /// Pointer target size for this breakpoint — bigger on touch.
    touch_target: Option<gpui::Pixels>,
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
    /// Group members the `@` picker can name. Empty in a one-to-one chat.
    mention_members: Vec<MentionCandidate>,
    mention_open: bool,
    mention_index: usize,
    mention_query: String,
    mention_at: usize,
    /// Names inserted from the picker, kept so send can rewrite them.
    chosen_mentions: Vec<(String, String)>,
    /// Voice-effect chips stay behind this control until asked for.
    voice_fx_open: bool,
}

impl EventEmitter<InputAreaEvent> for InputAreaView {}

impl InputAreaView {
    pub fn init_bindings(cx: &mut App) {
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
        cx.subscribe(&emoji_search, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        Self {
            emoji_open: false,
            attach_open: false,
            attach_index: 0,
            attach_focus: cx.focus_handle().tab_stop(true),
            attach_menu_focus: cx.focus_handle(),
            quick_matches: Vec::new(),
            emoji_search,
            picker_tab: PickerTab::default(),
            recent_media: Vec::new(),
            sticker_pack: Some(crate::components::sticker_packs::PACKS[0].0.into()),
            input,
            language: crate::i18n::Language::current(),
            is_recording: false,
            editing: false,
            edit_pending: false,
            recording_started_at: None,
            levels: [0.; 32],
            reply: None,
            height: None,
            touch_target: None,
            typing_state: TypingState::default(),
            typing_monitor_task: None,
            // Whether the browser has an Opus encoder, which is the one
            // thing that can make this control a promise it cannot keep.
            // Where it does, every arrangement a page can be in has somewhere
            // to send what it encodes: a daemon over the bridge, the tab
            // holding the account, or the page's own session.
            can_record: velo_audio::can_record(),
            mention_members: Vec::new(),
            mention_open: false,
            mention_index: 0,
            mention_query: String::new(),
            mention_at: 0,
            chosen_mentions: Vec::new(),
            voice_fx_open: false,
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
                if self.mention_open {
                    self.pick_mention(window, cx);
                } else {
                    self.submit_input(window, cx);
                }
            }
            InputEvent::Change => {
                // Handle typing indicator - minimal work, no notify
                self.on_keystroke(cx);
                self.follow_quick_replies(window, cx);
                self.follow_mentions(cx);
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
    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn review_open_mentions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.swap_text("@", window, cx);
        self.follow_mentions(cx);
    }

    /// Who the open group can mention. Called when the conversation or its
    /// roster changes, never from the parent's per-frame layout pass.
    pub fn set_mention_members(&mut self, members: Vec<MentionCandidate>, cx: &mut Context<Self>) {
        if self.mention_members != members {
            self.mention_members = members;
            if self.mention_open {
                self.refresh_mention_matches();
            }
            cx.notify();
        }
    }

    fn close_mentions(&mut self) {
        self.mention_open = false;
        self.mention_index = 0;
        self.mention_query.clear();
    }

    fn follow_mentions(&mut self, cx: &mut Context<Self>) {
        if self.mention_members.is_empty() || self.editing {
            if self.mention_open {
                self.close_mentions();
                cx.notify();
            }
            return;
        }
        let text = self.input.read(cx).text().to_string();
        let cursor = self.input.read(cx).cursor();
        match mention_query(&text, cursor) {
            Some((at, query)) => {
                let matches = matching_members(&self.mention_members, &query);
                if matches.is_empty() {
                    if self.mention_open {
                        self.close_mentions();
                        cx.notify();
                    }
                    return;
                }
                let changed =
                    !self.mention_open || self.mention_query != query || self.mention_at != at;
                self.mention_open = true;
                self.mention_query = query;
                self.mention_at = at;
                if changed {
                    self.mention_index = 0;
                } else if self.mention_index >= matches.len() {
                    self.mention_index = matches.len() - 1;
                }
                cx.notify();
            }
            None => {
                if self.mention_open {
                    self.close_mentions();
                    cx.notify();
                }
            }
        }
    }

    fn refresh_mention_matches(&mut self) {
        let matches = matching_members(&self.mention_members, &self.mention_query);
        if matches.is_empty() {
            self.close_mentions();
        } else if self.mention_index >= matches.len() {
            self.mention_index = matches.len() - 1;
        }
    }

    fn mention_matches(&self) -> Vec<MentionCandidate> {
        matching_members(&self.mention_members, &self.mention_query)
    }

    fn pick_mention(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let matches = self.mention_matches();
        let Some(choice) = matches.get(self.mention_index).cloned() else {
            self.close_mentions();
            cx.notify();
            return;
        };
        let text = self.input.read(cx).text().to_string();
        let cursor = self.input.read(cx).cursor().min(text.len());
        let at = self.mention_at.min(cursor);
        if at > text.len() || !text.is_char_boundary(at) || !text.is_char_boundary(cursor) {
            self.close_mentions();
            return;
        }
        let mut next = String::new();
        next.push_str(&text[..at]);
        next.push('@');
        next.push_str(&choice.label);
        next.push(' ');
        next.push_str(&text[cursor..]);
        let caret = at + 1 + choice.label.len() + 1;
        self.input.update(cx, |state, cx| {
            state.set_value(&next, window, cx);
            state.set_cursor_position(position_at(&next, caret), window, cx);
        });
        if !self
            .chosen_mentions
            .iter()
            .any(|(label, jid)| label == &choice.label && jid == &choice.jid)
        {
            self.chosen_mentions
                .push((choice.label.clone(), choice.jid.clone()));
        }
        self.close_mentions();
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    fn handle_mention_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.mention_open {
            return false;
        }
        let count = self.mention_matches().len();
        if count == 0 {
            self.close_mentions();
            return false;
        }
        match key {
            "down" => {
                self.mention_index = (self.mention_index + 1) % count;
                cx.notify();
                true
            }
            "up" => {
                self.mention_index = (self.mention_index + count - 1) % count;
                cx.notify();
                true
            }
            "escape" => {
                self.close_mentions();
                cx.notify();
                true
            }
            "tab" => {
                self.pick_mention(window, cx);
                true
            }
            _ => false,
        }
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
        let old = self.input.read(cx).text().to_string();
        self.input.update(cx, |state, cx| {
            state.set_value(new_text, window, cx);
            // Multi-line `set_value` parks the caret at the start. A restored
            // draft is continued from its end, including an unfinished `@`.
            state.set_cursor_position(position_at(new_text, new_text.len()), window, cx);
        });
        self.close_mentions();
        self.chosen_mentions.clear();
        self.voice_fx_open = false;
        self.follow_mentions(cx);
        old
    }

    /// Read, trim-check, clear and emit the composed message (Enter and the
    /// send button share this path).
    fn submit_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit_pending {
            return;
        }
        let mut text = self.input.read(cx).text().to_string();
        if text.trim().is_empty() {
            return;
        }
        // A shortcut sent as it is goes out as its text.
        if let Some(expansion) = crate::labs::current().quick_reply(text.trim())
            && text.trim().starts_with('/')
        {
            text = expansion.to_string();
        }
        self.quick_matches.clear();
        let (text, mentions) = if self.editing {
            (text, Vec::new())
        } else {
            rewrite_chosen(&text, &self.chosen_mentions)
        };
        self.chosen_mentions.clear();
        self.close_mentions();
        self.input.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.stop_typing_internal(cx);
        cx.emit(InputAreaEvent::SendMessage { text, mentions });
    }

    /// Empty the field, once what was in it has been handed elsewhere.
    pub fn clear_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |state, cx| state.set_value("", window, cx));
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
        cx.notify();
    }

    pub fn set_reply(&mut self, reply: Option<ReplyDraft>, cx: &mut Context<Self>) {
        self.reply = reply;
        cx.notify();
    }

    fn clear_reply(&mut self, cx: &mut Context<Self>) {
        self.reply = None;
        cx.emit(InputAreaEvent::CancelReply);
        cx.notify();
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
        if self.language != language {
            self.language = language;
            self.input.update(cx, |input, cx| {
                input.set_placeholder(crate::tr!(TypeAMessage), window, cx)
            });
        }
        let is_recording = self.is_recording;
        let entity = cx.entity().clone();
        // The composer draws itself into the slot the layout gave it. Owning
        // a height constant of its own is what used to clip it by 6px on
        // mobile, where the layout said 56 and this said 62.
        let metrics = cx.product().metrics;
        let height = self.height.unwrap_or_else(|| metrics.composer_height());
        let control = self.touch_target.unwrap_or_else(|| metrics.icon_button());

        if is_recording {
            return div()
                .min_h(height)
                .flex_shrink_0()
                .flex()
                .flex_col()
                .justify_center()
                .py(metrics.space_sm())
                .px(metrics.space_md())
                .occlude()
                .rounded(metrics.composer_radius())
                .bg(cx.theme().popover)
                .when(!liquid_glass::active(cx), |el| el.shadow_md())
                .when(liquid_glass::active(cx), |el| {
                    liquid_glass::glass_panel(
                        liquid_glass::composer_glints(el, cx),
                        Surface::Composer,
                        cx,
                    )
                })
                .child(self.render_recording(control, metrics, cx))
                .into_any_element();
        }
        div()
            // A floor, not a ceiling: the layout's slot is what an empty
            // composer occupies, and the field grows the strip from there.
            .min_h(height)
            .flex_shrink_0()
            .flex()
            .flex_col()
            .justify_center()
            .py(metrics.space_sm())
            .px(metrics.space_md())
            .occlude()
            .rounded(metrics.composer_radius())
            .bg(cx.theme().popover)
            .when(!liquid_glass::active(cx), |el| el.shadow_md())
            .when(liquid_glass::active(cx), |el| {
                liquid_glass::glass_panel(
                    liquid_glass::composer_glints(el, cx),
                    Surface::Composer,
                    cx,
                )
            })
            .children(self.editing.then(|| {
                let entity = entity.clone();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(if self.edit_pending {
                        crate::tr!(SavingEdit)
                    } else {
                        crate::tr!(EditingMessage)
                    })
                    .child(
                        Button::new("cancel-edit")
                            .ghost()
                            .label(crate::tr!(Cancel))
                            .disabled(self.edit_pending)
                            .on_click(move |_, _, cx| {
                                entity.update(cx, |_, cx| cx.emit(InputAreaEvent::CancelEdit));
                            }),
                    )
            }))
            .children(
                self.reply
                    .clone()
                    .filter(|_| !self.editing)
                    .map(|reply| render_reply_bar(reply, entity.clone(), metrics, cx)),
            )
            .children(
                (self.emoji_open && !is_recording).then(|| self.render_emoji_picker(metrics, cx)),
            )
            .children(
                (self.mention_open && !is_recording)
                    .then(|| self.render_mention_picker(metrics, cx)),
            )
            .when(!self.quick_matches.is_empty() && !is_recording, |el| {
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
            .child(self.render_composer(control, metrics, cx))
            .into_any_element()
    }
}

impl InputAreaView {
    /// The stickers and GIFs the panel offers, newest first.
    pub fn set_recent_media(&mut self, media: Vec<PickerMedia>, cx: &mut Context<Self>) {
        self.recent_media = media;
        cx.notify();
    }

    /// The panel: a tab row over whichever page is showing. A page swaps in
    /// when the tab changes, and its tiles pop and jiggle in whenever the
    /// tab or the search changes, so a new result set is seen to arrive.
    fn render_emoji_picker(
        &self,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tab = self.picker_tab;
        let query = self.emoji_search.read(cx).value().to_lowercase();
        let tab_button = |which: PickerTab, label: &'static str, cx: &mut Context<Self>| {
            let selected = tab == which;
            let primary = cx.theme().primary;
            div()
                .id(("picker-tab", which as usize))
                .px(metrics.space_lg())
                .py(metrics.space_xs())
                .rounded_full()
                .cursor_pointer()
                .text_size(metrics.text_small())
                .when(selected, |el| {
                    el.bg(primary.opacity(0.18))
                        .text_color(primary)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                })
                .when(!selected, |el| {
                    el.text_color(cx.theme().muted_foreground)
                        .hover(|style| style.bg(cx.theme().secondary))
                })
                .on_click(cx.listener(move |view, _, window, cx| {
                    if view.picker_tab != which {
                        view.emoji_search
                            .update(cx, |state, cx| state.set_value("", window, cx));
                        window.focus(&view.emoji_search.read(cx).focus_handle(cx), cx);
                    }
                    view.picker_tab = which;
                    cx.notify();
                }))
                .child(label)
        };
        let tabs = div()
            .flex()
            .gap(metrics.space_sm())
            .child(tab_button(PickerTab::Emoji, crate::tr!(PickerEmoji), cx))
            .child(tab_button(
                PickerTab::Stickers,
                crate::tr!(PickerStickers),
                cx,
            ))
            .child(tab_button(PickerTab::Gifs, crate::tr!(PickerGifs), cx));
        let page = match tab {
            PickerTab::Emoji => self.render_emoji_page(metrics, cx).into_any_element(),
            PickerTab::Stickers | PickerTab::Gifs => self
                .render_media_page(tab == PickerTab::Stickers, &query, metrics, cx)
                .into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_sm())
            .child(tabs)
            .child(crate::motion::swap_in(
                div().child(page),
                gpui::ElementId::Name(format!("picker-page-{}", tab.key()).into()),
            ))
    }

    /// Stickers or GIFs already in the account's chats, as tiles.
    fn render_media_page(
        &self,
        stickers: bool,
        query: &str,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // A search looks through every pack and your chats at once; without
        // one, the shelf the chips picked.
        let mut builtin = crate::components::sticker_packs::tiles();
        let user_shelves = crate::components::sticker_packs::user_shelves();
        builtin.extend(
            user_shelves
                .iter()
                .flat_map(|shelf| shelf.tiles.iter().cloned()),
        );
        let shelf = self.sticker_pack.clone();
        let from_chats = self
            .recent_media
            .iter()
            .filter(|item| item.sticker == stickers);
        let tiles: Vec<&PickerMedia> = if stickers && query.is_empty() {
            match shelf.as_deref() {
                Some(pack) => builtin
                    .iter()
                    .filter(|item| {
                        item.builtin
                            .as_deref()
                            .map(crate::components::sticker_packs::pack_of)
                            == Some(pack)
                    })
                    .collect(),
                None => from_chats.take(60).collect(),
            }
        } else if stickers {
            builtin
                .iter()
                .chain(from_chats)
                .filter(|item| item.label.to_lowercase().contains(query))
                .take(60)
                .collect()
        } else {
            from_chats
                .filter(|item| query.is_empty() || item.label.to_lowercase().contains(query))
                .take(60)
                .collect()
        };
        let empty = tiles.is_empty();
        let shelf_chip = |pack: Option<gpui::SharedString>,
                          label: gpui::SharedString,
                          cx: &mut Context<Self>| {
            let selected = shelf == pack;
            let primary = cx.theme().primary;
            div()
                .id(gpui::ElementId::Name(format!("shelf-{label}").into()))
                .px(metrics.space_md())
                .py(metrics.space_xxs())
                .rounded_full()
                .cursor_pointer()
                .text_size(metrics.text_small())
                .border_1()
                .border_color(if selected { primary } else { cx.theme().border })
                .when(selected, |el| {
                    el.bg(primary.opacity(0.14)).text_color(primary)
                })
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.sticker_pack = pack.clone();
                    cx.notify();
                }))
                .child(label)
        };
        let shelves = stickers.then(|| {
            let mut row = div().flex().flex_wrap().gap(metrics.space_sm());
            for (pack, label) in crate::components::sticker_packs::PACKS {
                row = row.child(shelf_chip(Some(pack.into()), label.into(), cx));
            }
            for user in &user_shelves {
                row = row.child(shelf_chip(Some(user.id.clone()), user.title.clone(), cx));
            }
            let primary = cx.theme().primary;
            row.child(shelf_chip(None, "From chats".into(), cx)).child(
                div()
                    .id("shelf-add")
                    .debug_selector(|| "sticker-add".into())
                    .flex()
                    .items_center()
                    .gap(metrics.space_xxs())
                    .px(metrics.space_md())
                    .py(metrics.space_xxs())
                    .rounded_full()
                    .cursor_pointer()
                    .text_size(metrics.text_small())
                    .text_color(primary)
                    .border_1()
                    .border_color(primary.opacity(0.5))
                    .hover(move |style| style.bg(primary.opacity(0.12)))
                    .child(
                        Icon::new(crate::components::ProductIcon::Import)
                            .size(metrics.icon_small()),
                    )
                    .child("Add stickers")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(InputAreaEvent::ImportStickers))),
            )
        });
        let tile = metrics.touch_target() * 1.9;
        // Keyed by what is showing, so a new search replays the arrival.
        let round = format!(
            "{}-{}-{query}",
            if stickers { "s" } else { "g" },
            shelf.as_deref().unwrap_or("chats")
        );
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_sm())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(metrics.space_sm())
                    .child(div().flex_1().child(Input::new(&self.emoji_search)))
                    .child(
                        Button::new("emoji-close")
                            .icon(IconName::Close)
                            .ghost()
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.emoji_open = false;
                                window.focus(&view.focus_handle(cx), cx);
                                cx.notify();
                            })),
                    ),
            )
            .children(shelves)
            .child(
                div()
                    .id(if stickers { "sticker-grid" } else { "gif-grid" })
                    .h(metrics.touch_target() * 4.2)
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .gap(metrics.space_sm())
                    .children(tiles.into_iter().enumerate().map(|(index, item)| {
                        let chat_jid = item.chat_jid.clone();
                        let message_id = item.message_id.clone();
                        let builtin = item.builtin.clone();
                        let hover = cx.theme().secondary;
                        let jiggle = crate::motion::travel(metrics.space_xs());
                        div()
                            .id(gpui::ElementId::Name(
                                format!("picker-{round}-{}", item.message_id).into(),
                            ))
                            .size(tile)
                            .p(metrics.space_xs())
                            .rounded(metrics.radius_lg())
                            .cursor_pointer()
                            .relative()
                            .hover(move |style| style.bg(hover))
                            .tooltip({
                                let label: gpui::SharedString = item.label.clone().into();
                                move |window, cx| {
                                    gpui_component::tooltip::Tooltip::new(label.clone())
                                        .build(window, cx)
                                }
                            })
                            .on_click(cx.listener(move |view, _, window, cx| {
                                cx.emit(match &builtin {
                                    Some(name) => InputAreaEvent::SendBuiltinSticker(name.clone()),
                                    None => InputAreaEvent::SendExisting {
                                        chat_jid: chat_jid.clone(),
                                        message_id: message_id.clone(),
                                    },
                                });
                                view.emoji_open = false;
                                window.focus(&view.focus_handle(cx), cx);
                                cx.notify();
                            }))
                            .child(
                                gpui::img(item.image.clone())
                                    .size_full()
                                    .object_fit(gpui::ObjectFit::Contain)
                                    .rounded(metrics.radius_md()),
                            )
                            .with_animation(
                                gpui::ElementId::Name(
                                    format!("jiggle-{round}-{index}").into(),
                                ),
                                gpui::Animation::new(crate::motion::duration(
                                    std::time::Duration::from_millis(380 + (index as u64 % 8) * 35),
                                ))
                                .with_easing(gpui::ease_out_quint()),
                                move |el, t| {
                                    // A pop in from small, with a fading
                                    // side-to-side wiggle on the way.
                                    let wobble = (t * std::f32::consts::PI * 4.0).sin()
                                        * (1.0 - t);
                                    el.opacity(0.2 + 0.8 * t).left(jiggle * wobble)
                                },
                            )
                    })),
            )
            .when(empty, |el| {
                el.child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().muted_foreground)
                        .child(if stickers {
                            "Nothing here yet. Stickers you send or receive show up under From chats, and Attach → Sticker from image makes your own."
                        } else {
                            crate::tr!(GifPickerEmpty)
                        }),
                )
            })
    }

    fn render_emoji_page(
        &self,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let entity = cx.entity();
        let query = self.emoji_search.read(cx).value();
        let dismiss = entity.clone();
        div().pb(metrics.space_md()).child(super::emoji_grid::grid(
            "composer-grid",
            &query,
            self.emoji_search.clone(),
            metrics,
            cx,
            move |emoji, window, cx| {
                entity.update(cx, |view, cx| {
                    view.input.update(cx, |state, cx| {
                        state.replace_text_in_range(None, emoji, window, cx)
                    });
                    super::emoji_grid::record(emoji);
                    window.focus(&view.focus_handle(cx), cx);
                    cx.notify();
                });
            },
            move |window, cx| {
                dismiss.update(cx, |view, cx| {
                    view.emoji_open = false;
                    window.focus(&view.focus_handle(cx), cx);
                    cx.notify();
                })
            },
        ))
    }

    fn render_mention_picker(
        &self,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let matches = self.mention_matches();
        let selected = self.mention_index;
        let hover = cx.theme().secondary;
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_xxs())
            .pb(metrics.space_sm())
            .child(
                div()
                    .px(metrics.space_md())
                    .text_size(metrics.text_micro())
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::tr!(MentionSomeone)),
            )
            .children(matches.into_iter().enumerate().map(|(index, member)| {
                let pick = member.clone();
                div()
                    .id(("mention-choice", index))
                    .debug_selector(move || format!("mention-{index}"))
                    .flex()
                    .items_center()
                    .gap(metrics.space_md())
                    .px(metrics.space_md())
                    .py(metrics.space_xs())
                    .rounded(metrics.radius_md())
                    .cursor_pointer()
                    .when(index == selected, |row| row.bg(hover))
                    .hover(move |style| style.bg(hover))
                    .child(Avatar::new(
                        member.jid.clone(),
                        &member.label,
                        metrics.avatar_inline(),
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(metrics.text_body())
                            .child(member.label.clone()),
                    )
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.mention_index = index;
                        view.mention_query = pick.label.clone();
                        view.pick_mention(window, cx);
                    }))
            }))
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

        div()
            .key_context("MessageComposer")
            .capture_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                if view.handle_mention_key(event.keystroke.key.as_str(), window, cx) {
                    cx.stop_propagation();
                    window.prevent_default();
                }
            }))
            .on_action(|action: &Enter, _, cx| {
                if !action.shift {
                    // The textarea propagates submission. Consume it here so
                    // GPUI cannot also insert the key's newline as text input.
                    cx.stop_propagation();
                }
            })
            .flex()
            .items_center()
            .gap(metrics.space_md())
            .child(self.render_attach_menu(attach_entity, control, metrics, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .rounded(metrics.composer_radius() - metrics.space_sm())
                    .px(metrics.space_lg())
                    .child(
                        Textarea::new(&self.input)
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
                            .readonly(self.edit_pending)
                            .appearance(false)
                            .bordered(false)
                            .w_full(),
                    )
                    .map(|field| {
                        let base = cx.theme().secondary;
                        let tint = cx.theme().primary;
                        let opacity = if liquid_glass::active(cx) { 0.38 } else { 1. };
                        if cx.reduce_motion() {
                            return field.bg(base.opacity(opacity)).into_any_element();
                        }
                        crate::motion::transition(
                            field,
                            "compose-ink",
                            has_text,
                            move |field, value| {
                                field.bg(base
                                    .blend(tint.opacity(value.clamp(0., 1.) * 0.07))
                                    .opacity(opacity))
                            },
                        )
                    }),
            )
            .child(
                parts::icon_button(
                    "emoji",
                    Icon::new(ProductIcon::Smile),
                    crate::tr!(EmojiGifsStickers),
                    control,
                )
                .disabled(self.edit_pending)
                .on_click(cx.listener(|view, _, window, cx| {
                    view.emoji_open = !view.emoji_open;
                    if view.emoji_open {
                        super::emoji_grid::reset_cursor();
                        if view.picker_tab == PickerTab::Emoji {
                            window.focus(&view.emoji_search.read(cx).focus_handle(cx), cx);
                        }
                        cx.emit(InputAreaEvent::PickerOpened);
                    }
                    cx.notify();
                })),
            )
            // Record or send, never both: which one is available follows
            // whether there is anything to send, the way every messaging
            // client behaves.
            .children((has_text && !self.editing).then(|| {
                let schedule = entity.clone();
                Button::new("schedule")
                    .rounded_full()
                    .accessibility_label(crate::tr!(ScheduleMessage))
                    .icon(ProductIcon::CalendarClock)
                    .ghost()
                    .tooltip(crate::tr!(ScheduleMessage))
                    .w(control)
                    .h(control)
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        schedule.update(cx, |view, cx| {
                            let text = view.input.read(cx).text().to_string();
                            if !text.trim().is_empty() {
                                cx.emit(InputAreaEvent::ScheduleText(text));
                            }
                        });
                    })
                    .map(|button| crate::motion::swap_in(button, "composer-schedule-in"))
            }))
            .child(if has_text || self.editing {
                Button::new("send")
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
            })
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
        let rows: [(ProductIcon, &'static str, gpui::Hsla, AttachChoice); 8] = [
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
                AttachChoice::Files(AttachmentCategory::Sticker),
            ),
        ];
        let selected = self.attach_index;
        let keyboard_rows = rows.clone();
        let keyboard = entity.clone();
        let open = self.attach_open;
        let editing = self.editing;
        let trigger = parts::icon_button(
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
                    .gap(metrics.space_md())
                    .child(
                        parts::icon_button(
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
                            .child(render_level(self.levels, metrics, cx)),
                    )
                    .child(
                        parts::icon_button(
                            "voice-changer",
                            Icon::new(ProductIcon::Mic),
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
                        parts::icon_button(
                            "send-recording",
                            Icon::new(IconName::ArrowRight),
                            crate::tr!(SendVoiceMessage),
                            control,
                        )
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

/// The message being replied to, above the field, with a way to drop it.
fn render_reply_bar(
    reply: ReplyDraft,
    entity: Entity<InputAreaView>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let hue = cx.product().speaker(&reply.sender);
    let replying_to = crate::tr!(
        replying_to,
        reply.sender_label(crate::i18n::Language::current())
    );
    let summary = if reply.preview.is_empty() {
        reply
            .kind
            .map(|kind| crate::i18n::Language::current().quoted_kind(kind))
            .unwrap_or_default()
            .to_owned()
    } else {
        reply.preview
    };

    div()
        .flex()
        .items_center()
        .gap(metrics.space_md())
        .pb(metrics.space_md())
        .child(
            div()
                .w(metrics.selection_bar_width())
                .h(metrics.avatar_inline())
                .rounded_full()
                .flex_shrink_0()
                .bg(hue),
        )
        .child(
            parts::detail_stack()
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(hue)
                        .child(replying_to),
                )
                .child(
                    parts::one_line()
                        .text_size(metrics.text_secondary())
                        .text_color(cx.theme().muted_foreground)
                        .child(summary),
                ),
        )
        .child(
            Button::new("cancel-reply")
                .icon(IconName::Close)
                .ghost()
                .xsmall()
                .tooltip(crate::tr!(CancelReply))
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    entity.update(cx, |view, cx| view.clear_reply(cx));
                }),
        )
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, sync::Arc};

    use gpui::{
        AppContext as _, ClipboardItem, Entity, Image, ImageFormat, IntoElement, Keystroke,
        ParentElement, Render, Styled as _, Subscription, Window, div, px, size,
    };

    use super::{InputAreaEvent, InputAreaView, ReplyDraft};
    use crate::platform::picker::AttachmentCategory;

    struct ComposerHarness {
        input: Entity<InputAreaView>,
    }

    struct ComposerFixture {
        cx: gpui::HeadlessAppContext,
        window: gpui::WindowHandle<ComposerHarness>,
        input: Entity<InputAreaView>,
        paste_requests: Rc<RefCell<usize>>,
        _events: Subscription,
    }

    impl ComposerHarness {
        fn new(window: &mut Window, cx: &mut gpui::Context<Self>) -> Self {
            let input = cx.new(|cx| InputAreaView::new(window, cx));
            Self { input }
        }
    }

    impl Render for ComposerHarness {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            div().size_full().child(self.input.clone())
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
        };
        assert_eq!(draft.sender_label(Language::Portuguese), "Você");
        assert_eq!(draft.sender_label(Language::English), "You");
        let quote: velo_core::QuotedMessage = draft.clone().into();
        assert_eq!(quote.sender_name, "Account owner");
        draft.sender_is_self = false;
        draft.sender_name = "Você".into();
        assert_eq!(draft.sender_label(Language::English), "Você");
    }

    fn setup() -> ComposerFixture {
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

    struct VisualComposerFixture {
        input: Entity<InputAreaView>,
        cx: gpui::VisualTestContext,
        attachment_categories: Rc<RefCell<Vec<AttachmentCategory>>>,
        _events: Subscription,
    }

    fn visual_setup(cx: &mut gpui::TestAppContext) -> VisualComposerFixture {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let mut input_entity = None;
        let window = cx.open_window(size(px(640.), px(120.)), |window, cx| {
            let input = cx.new(|cx| InputAreaView::new(window, cx));
            input_entity = Some(input.clone());
            ComposerHarness { input }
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
                if let InputAreaEvent::SendMessage { text, .. } = event {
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
                if let InputAreaEvent::SendMessage { text, .. } = event {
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
    fn at_opens_the_group_mention_picker_and_enter_inserts_without_sending(
        test_cx: &mut gpui::TestAppContext,
    ) {
        let VisualComposerFixture {
            mut cx,
            input,
            _events,
            ..
        } = visual_setup(test_cx);
        let sent = Rc::new(RefCell::new(Vec::new()));
        let observed = sent.clone();
        cx.update(|_window, cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if let InputAreaEvent::SendMessage { text, .. } = event {
                    observed.borrow_mut().push(text.clone());
                }
            })
            .detach();
            input.update(cx, |view, cx| {
                view.set_mention_members(
                    vec![crate::components::MentionCandidate {
                        jid: "559900000002@s.whatsapp.net".into(),
                        label: "Ana".into(),
                    }],
                    cx,
                );
            });
        });
        cx.update(|window, cx| {
            input.update(cx, |view, cx| {
                view.swap_text("@", window, cx);
                view.follow_mentions(cx);
            });
            window.draw(cx).clear(cx);
        });
        cx.read(|cx| assert!(input.read(cx).mention_open));
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.read(|cx| {
            assert_eq!(input.read(cx).input.read(cx).text().to_string(), "@Ana ");
            assert!(!input.read(cx).mention_open);
        });
        assert!(sent.borrow().is_empty(), "Enter picked a mention and sent");
        cx.update(|window, cx| {
            input.update(cx, |view, cx| view.submit_input(window, cx));
        });
        cx.run_until_parked();
        assert_eq!(&*sent.borrow(), &["@559900000002 "]);
    }

    #[gpui::test]
    fn switching_the_draft_clears_the_mention_picker(test_cx: &mut gpui::TestAppContext) {
        let VisualComposerFixture {
            mut cx,
            input,
            _events,
            ..
        } = visual_setup(test_cx);
        cx.update(|window, cx| {
            input.update(cx, |view, cx| {
                view.set_mention_members(
                    vec![crate::components::MentionCandidate {
                        jid: "559900000002@s.whatsapp.net".into(),
                        label: "Ana".into(),
                    }],
                    cx,
                );
                view.swap_text("@A", window, cx);
                view.follow_mentions(cx);
                assert!(view.mention_open);
                view.swap_text("hello", window, cx);
                assert!(!view.mention_open);
                assert!(view.chosen_mentions.is_empty());
            });
        });
    }
}
