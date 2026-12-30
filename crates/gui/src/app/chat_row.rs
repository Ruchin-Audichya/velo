//! What a conversation row shows, worked out once per frame.
//!
//! Everything a row needs is derived here so the renderer stays declarative
//! and the decisions — which preview wins, whose tick to draw, whether the
//! badge is a count or a dot — can be tested without a window.

use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::sync::Arc;
use velo_core::{
    Chat, ChatMessage, GroupHierarchy, MediaType, MessageStatus, QuotedKind, SubgroupKind,
    SystemNotice, TypingSummary, format_duration, plain_message_text,
};

/// The badge at the end of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    None,
    /// How many messages arrived unread.
    Count(u32),
    /// Marked unread by hand. WhatsApp's `-1` sentinel: a badge with no
    /// number, so it is drawn as a dot rather than a pill containing a bullet.
    Marked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatKind {
    Direct,
    Group,
    Channel,
}

impl ChatKind {
    pub fn of(chat: &Chat) -> Self {
        if chat.jid.ends_with("@newsletter") {
            Self::Channel
        } else if chat.is_group {
            Self::Group
        } else {
            Self::Direct
        }
    }
}

/// The glyph in front of a media preview, so `Photo` is recognisable before
/// the word is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewGlyph {
    Image,
    Video,
    Audio,
    Document,
    Sticker,
    VoiceCall,
    VideoCall,
    /// One that rang here and nobody answered.
    MissedCall,
    Poll,
}

impl PreviewGlyph {
    pub(crate) fn of(media_type: &MediaType) -> Self {
        match media_type {
            MediaType::Image => Self::Image,
            MediaType::Video => Self::Video,
            MediaType::Audio => Self::Audio,
            MediaType::Document => Self::Document,
            MediaType::Sticker => Self::Sticker,
        }
    }

    pub(crate) fn quoted(kind: QuotedKind) -> Self {
        match kind {
            QuotedKind::Image => Self::Image,
            QuotedKind::Video => Self::Video,
            QuotedKind::Audio => Self::Audio,
            QuotedKind::Document => Self::Document,
            QuotedKind::Sticker => Self::Sticker,
            QuotedKind::Poll => Self::Poll,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Image => crate::tr!(Photo),
            Self::Video => crate::tr!(Video),
            Self::Audio => crate::tr!(VoiceMessage),
            Self::Document => crate::tr!(Document),
            Self::Sticker => crate::tr!(StickerText),
            Self::VoiceCall | Self::MissedCall => crate::tr!(VoiceCall),
            Self::VideoCall => crate::tr!(VideoCall),
            Self::Poll => crate::tr!(AttachPoll),
        }
    }
}

/// The second line of a row.
#[derive(Debug, Clone, PartialEq)]
pub enum Preview {
    /// The conversation exists but has no messages yet.
    Empty,
    /// Somebody is typing. Outranks the last message: it is the newer fact,
    /// and it is the one that expires.
    Typing(TypingSummary),
    /// An unsent draft, which outranks the last message because it is what the
    /// user will want to come back to.
    Draft(String),
    Message {
        /// `Ana:` in a group, `You:` for our own last message.
        prefix: Option<String>,
        glyph: Option<PreviewGlyph>,
        text: String,
        /// The tick, when the last message is ours.
        status: Option<MessageStatus>,
    },
}

/// What the list of Chats shows of the last message besides its words. Only
/// where the preview is that message, not a draft or somebody typing.
#[derive(Debug, Clone, PartialEq)]
pub enum PreviewDetail {
    None,
    /// A photo, a video or a sticker. See [`super::row_pictures`].
    Picture {
        key: String,
        /// Shown whole rather than filling its frame.
        whole: bool,
    },
    /// A voice note: how long it is and what it looks like.
    Voice {
        secs: u32,
        waveform: Arc<Vec<u8>>,
    },
}

/// One row of the conversation list, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatRow {
    pub jid: String,
    pub name: String,
    pub kind: ChatKind,
    pub disambiguator: Option<String>,
    pub is_group: bool,
    pub group_hierarchy: Option<GroupHierarchy>,
    /// The visual role label for a community or subgroup.
    pub hierarchy_label: Option<&'static str>,
    /// Tree presentation assigned by the chat-list projection.
    pub tree_depth: u8,
    pub community_toggle_visible: bool,
    pub community_expanded: bool,
    pub hierarchy_context: bool,
    pub avatar_key: Option<String>,
    pub timestamp: Option<DateTime<Utc>>,
    pub unread: Unread,
    /// One of the unread messages tags this account or answers it.
    pub for_me: bool,
    pub preview: Preview,
    pub detail: PreviewDetail,
    pub pinned: bool,
    pub pinned_at: Option<DateTime<Utc>>,
    pub muted_until: Option<DateTime<Utc>>,
    pub archived: bool,
    /// A community header drawn from its groups because the community
    /// itself is not a chat here: clicking it folds the community rather
    /// than opening a conversation that does not exist.
    pub synthetic_community: bool,
    /// Whose chat this is, while the list shows several accounts together.
    pub account: Option<Box<super::AccountRow>>,
}

/// Fast path for ordinary names. Keep the exact displayed text for
/// self-chat suffixes, truncated names and normalized whitespace.
pub(super) fn matches_query(chat: &Chat, own: bool, query: &str) -> bool {
    use crate::utils::contains_ignore_case;
    let name = &chat.name;
    let simple = !own
        && name.len() <= crate::utils::MAX_NAME_CHARS
        && name.is_ascii()
        && !name.starts_with(' ')
        && !name.ends_with(' ')
        && !name.contains("  ")
        && !name.bytes().any(|b| b != b' ' && b.is_ascii_control());
    let label;
    let visible = if simple {
        name.as_str()
    } else {
        label = display_name(name, own);
        label.as_str()
    };
    contains_ignore_case(visible, query) || contains_ignore_case(&chat.jid, query)
}

#[cfg(test)]
#[test]
fn search_keeps_the_same_matches_as_rendered_rows() {
    let mut chat = Chat::new("fixture@example.invalid".into());
    for name in [
        "Week End",
        "  week   end ",
        "ميرا",
        "İpek",
        "नमस्ते",
        "Mira\nLee",
        &"A".repeat(90),
    ] {
        chat.name = name.into();
        for own in [false, true] {
            let row = ChatRow::new(&chat, None, None, own);
            for query in [
                "week end",
                "ميرا",
                "i",
                "नमस्ते",
                "lee",
                "you",
                "example",
                "…",
                "unmatched",
            ] {
                assert_eq!(
                    matches_query(&chat, own, query),
                    crate::utils::contains_ignore_case(&row.name, query)
                        || crate::utils::contains_ignore_case(&row.jid, query)
                );
            }
        }
    }
}

impl ChatRow {
    /// Build the row for `chat`.
    ///
    /// `typing` and `draft` are transient state the front end owns; the chat
    /// itself knows nothing about either.
    pub fn new(
        chat: &Chat,
        typing: Option<TypingSummary>,
        draft: Option<&str>,
        is_own_number: bool,
    ) -> Self {
        let preview = preview_for(chat, typing, draft, is_own_number);
        let detail = match &preview {
            Preview::Message { .. } => chat.row_message().map_or(PreviewDetail::None, detail_for),
            _ => PreviewDetail::None,
        };
        Self {
            jid: chat.jid.clone(),
            name: display_name(&chat.name, is_own_number),
            kind: ChatKind::of(chat),
            disambiguator: None,
            is_group: chat.is_group,
            group_hierarchy: chat.group_hierarchy.clone(),
            hierarchy_label: hierarchy_label(chat.group_hierarchy.as_ref()),
            tree_depth: 0,
            community_toggle_visible: false,
            community_expanded: false,
            hierarchy_context: false,
            avatar_key: chat.avatar_cache_key.clone(),
            timestamp: chat.last_message_time,
            unread: if chat.unread_count > 0 {
                Unread::Count(chat.unread_count)
            } else if chat.manually_unread {
                Unread::Marked
            } else {
                Unread::None
            },
            for_me: chat.unread_for_me && chat.unread_count > 0,
            preview,
            detail,
            pinned: chat.pinned_at.is_some(),
            pinned_at: chat.pinned_at,
            muted_until: chat.muted_until,
            archived: chat.archived,
            synthetic_community: false,
            account: None,
        }
    }

    /// Whether the chat is another account's than the one shown: the shown
    /// account's connection must never be asked about it.
    pub fn is_elsewhere(&self) -> bool {
        self.account.as_ref().is_some_and(|account| !account.shown)
    }

    /// What tells this row from every other one drawn: two accounts can have
    /// a chat with the same person.
    pub fn element_key(&self) -> String {
        match self.account.as_ref().filter(|account| !account.shown) {
            Some(account) => format!("{}-{}", account.id.get(), self.jid),
            None => self.jid.clone(),
        }
    }

    /// Whether both rows stand for one chat of one account, whichever of the
    /// accounts is shown.
    pub fn is_same_chat(&self, other: &Self) -> bool {
        let account = |row: &Self| row.account.as_ref().map(|account| account.id);
        self.jid == other.jid && account(self) == account(other)
    }

    /// Whether the row's time and badge should read as "there is something
    /// here for you".
    pub fn has_unread(&self) -> bool {
        !matches!(self.unread, Unread::None)
    }
}

fn hierarchy_label(hierarchy: Option<&GroupHierarchy>) -> Option<&'static str> {
    match hierarchy? {
        GroupHierarchy::Community => Some(crate::tr!(Community)),
        GroupHierarchy::Subgroup { kind, .. } => Some(match kind {
            SubgroupKind::Announcement => crate::tr!(Announcement),
            SubgroupKind::General => crate::tr!(General),
            SubgroupKind::Regular | SubgroupKind::Other => crate::tr!(Subgroup),
        }),
        GroupHierarchy::Standalone => None,
    }
}

pub fn disambiguate_names(rows: &mut [ChatRow]) {
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    // A row nested under its community already has its context: every
    // community has an "Announcements", and tagging each one would only
    // add noise where the header above says which it is.
    for (index, row) in rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.tree_depth == 0)
    {
        by_name.entry(row.name.clone()).or_default().push(index);
    }
    for indices in by_name.values_mut().filter(|indices| indices.len() > 1) {
        indices.sort_by(|left, right| rows[*left].jid.cmp(&rows[*right].jid));
        for index in indices {
            rows[*index].disambiguator = Some(stable_disambiguator(&rows[*index].jid));
        }
    }
}

fn stable_disambiguator(jid: &str) -> String {
    let mut hash = 14_695_981_039_346_656_037u64;
    for byte in jid.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(1_099_511_628_211);
    }
    format!("{:04x}", hash >> 48)
}

fn preview_for(
    chat: &Chat,
    typing: Option<TypingSummary>,
    draft: Option<&str>,
    is_own_number: bool,
) -> Preview {
    // Ordered by which fact is most worth the one line available: someone
    // typing now, then something the user started writing, then history.
    if let Some(summary) = typing {
        return Preview::Typing(summary);
    }
    if let Some(draft) = draft.map(str::trim).filter(|d| !d.is_empty()) {
        return Preview::Draft(single_line(draft));
    }

    let Some(last) = chat.row_message() else {
        // A chat with a stored preview string but no loaded messages — the
        // list hydrates before the timeline does.
        return match chat.last_message.as_deref() {
            // The markers come out here too: this is the other way a
            // preview's text is produced, and the row that draws it takes
            // what it is given.
            Some(text) if !text.is_empty() => Preview::Message {
                prefix: None,
                glyph: None,
                text: single_line(&plain_message_text(text)),
                status: None,
            },
            _ => Preview::Empty,
        };
    };

    Preview::Message {
        prefix: prefix_for(chat, last),
        glyph: glyph_for(last),
        text: body_for(last),
        status: last.delivery_in(is_own_number),
    }
}

/// What kind of thing the last message is, when it is not words.
fn glyph_for(last: &ChatMessage) -> Option<PreviewGlyph> {
    if let Some(SystemNotice::Call(record)) = &last.system {
        return Some(if record.is_missed_inbound() {
            PreviewGlyph::MissedCall
        } else if record.is_video {
            PreviewGlyph::VideoCall
        } else {
            PreviewGlyph::VoiceCall
        });
    }
    if last.poll.is_some() {
        return Some(PreviewGlyph::Poll);
    }
    last.media.as_ref().map(|m| PreviewGlyph::of(&m.media_type))
}

fn detail_for(last: &ChatMessage) -> PreviewDetail {
    if last.revoked || last.system.is_some() {
        return PreviewDetail::None;
    }
    if let Some(media) = &last.media
        && matches!(media.media_type, MediaType::Audio)
        && let Some(secs) = media.duration_secs
        && let Some(waveform) = media.waveform.as_ref().filter(|wave| !wave.is_empty())
    {
        return PreviewDetail::Voice {
            secs,
            waveform: Arc::clone(waveform),
        };
    }
    super::row_pictures::picture_of(last).unwrap_or(PreviewDetail::None)
}

/// Who wrote the last message, when that is not obvious from the row itself.
fn prefix_for(chat: &Chat, last: &ChatMessage) -> Option<String> {
    // A call record and a group notice belong to the conversation rather than
    // to a side of it, so neither takes a "You:" or a sender name.
    if last.system.is_some() {
        return None;
    }
    if last.is_from_me {
        // The tick already says it is ours in a 1:1 chat; in a group the name
        // column is the group's, so the sender still needs saying.
        return chat.is_group.then(|| crate::tr!(You).to_string());
    }
    if !chat.is_group {
        return None;
    }
    chat.author_name(last)
        .map(|name| crate::utils::capped_name(&single_line(name)))
}

/// The preview text: a caption if there is one, otherwise the media's name.
fn body_for(last: &ChatMessage) -> String {
    if last.revoked {
        return crate::tr!(MessageDeleted).to_owned();
    }
    // A row nobody typed still happened, and a call is exactly the thing a
    // reader scans the list for. Its own sentence rather than the empty
    // string a message with no content would otherwise leave behind.
    if let Some(notice) = &last.system {
        return match notice {
            SystemNotice::Call(record) => crate::i18n::Language::current().call_summary(record),
            SystemNotice::GroupChanged(text) => single_line(text),
            SystemNotice::GroupMembership(event) => {
                single_line(&crate::i18n::Language::current().membership(event))
            }
        };
    }
    // The glyph before it already says that it is a poll.
    if let Some(poll) = &last.poll {
        return single_line(&poll.question);
    }
    if !last.content.is_empty() {
        // The markers come out here too. A preview is one unstyled line with
        // nowhere to put emphasis, and the bubble beside it already renders
        // the effect — a row still showing `*bold*` is the only place the
        // markup leaks.
        return single_line(&plain_message_text(&last.content));
    }
    // One of our own keeps its question beside the content.
    if let Some(poll) = &last.poll {
        return single_line(&plain_message_text(&poll.question));
    }
    match last.media.as_ref() {
        Some(media) => {
            // The glyph already says it is a document; its name says which.
            if let Some(name) = media
                .file_name
                .as_deref()
                .filter(|name| media.media_type == MediaType::Document && !name.trim().is_empty())
            {
                return single_line(name);
            }
            let label = PreviewGlyph::of(&media.media_type).label();
            // A voice note's length is the useful part of its preview — it is
            // the difference between "worth playing now" and "later".
            match media
                .duration_secs
                .filter(|_| matches!(media.media_type, MediaType::Audio | MediaType::Video))
            {
                Some(secs) => format!("{label} · {}", format_duration(secs)),
                None => label.to_string(),
            }
        }
        None => String::new(),
    }
}

/// The name as the list shows it.
///
/// WhatsApp marks the conversation with your own number "(You)", and it is
/// the one row where the name alone is ambiguous: a second number of yours is
/// saved under a person's name like any other contact, so without the suffix
/// it reads as somebody else.
pub fn display_name(name: &str, is_own_number: bool) -> String {
    let name = crate::utils::capped_name(&single_line(name));
    if is_own_number {
        crate::tr!(own_name, name)
    } else {
        name
    }
}

/// Collapse whitespace so a multi-line message cannot stretch a fixed row.
pub(crate) fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use velo_core::{ComposingKind, MediaContent, Typist, fixtures};

    /// The shared chat, under a name of its own: every assertion below is
    /// about the preview rather than about what the row is called, and a
    /// derived name would make the "(You)" test say two things at once.
    fn chat(is_group: bool) -> Chat {
        let mut chat = fixtures::chat(
            if is_group {
                fixtures::GROUP
            } else {
                fixtures::PEER
            },
            0,
        );
        chat.name = "Test".to_string();
        chat
    }

    fn message(from_me: bool, content: &str) -> ChatMessage {
        let mut msg = fixtures::message("ID", fixtures::PEER, content);
        msg.is_from_me = from_me;
        msg
    }

    fn audio(duration_secs: Option<u32>) -> MediaContent {
        MediaContent::audio(
            Arc::new(Vec::new()),
            "audio/ogg".to_string(),
            duration_secs,
            None,
        )
    }

    fn typing(name: &str) -> TypingSummary {
        TypingSummary {
            typists: vec![Typist {
                jid: format!("{name}@s.whatsapp.net"),
                name: name.to_string(),
            }],
            total: 1,
            kind: ComposingKind::Text,
        }
    }

    #[test]
    fn a_voice_note_and_a_photo_bring_more_than_their_word() {
        let mut chat = chat(false);
        let mut note = message(false, "");
        let mut voice = audio(Some(14));
        voice.waveform = Some(Arc::new(vec![1, 2, 3]));
        note.media = Some(voice);
        chat.messages.push(note);
        let detail = |chat: &Chat| ChatRow::new(chat, None, None, false).detail;
        assert_eq!(
            detail(&chat),
            PreviewDetail::Voice {
                secs: 14,
                waveform: Arc::new(vec![1, 2, 3])
            }
        );
        // Not while a draft or somebody typing has the line.
        let row = ChatRow::new(&chat, None, Some("draft"), false);
        assert_eq!(row.detail, PreviewDetail::None);
        let row = ChatRow::new(&chat, Some(typing("Ana")), None, false);
        assert_eq!(row.detail, PreviewDetail::None);

        let mut photo = message(false, "This morning");
        let mut media = MediaContent::image(Arc::new(vec![1]), "image/jpeg".into(), false);
        media.cache_key = Some("large".into());
        media.preview_cache_key = Some("small".into());
        photo.media = Some(media);
        chat.messages.push(photo);
        assert_eq!(
            detail(&chat),
            PreviewDetail::Picture {
                key: "small".into(),
                whole: false
            }
        );
        chat.messages.last_mut().unwrap().revoked = true;
        assert_eq!(detail(&chat), PreviewDetail::None);

        chat.messages.push(message(false, "words"));
        assert_eq!(detail(&chat), PreviewDetail::None);
    }

    #[test]
    fn a_poll_and_a_missed_call_say_what_they_are() {
        use velo_core::{CallOutcome, CallRecord, PollContent};
        let mut chat = chat(false);
        let mut poll = message(false, "");
        poll.poll = Some(PollContent {
            question: "Which trail\non Sunday?".into(),
            options: vec!["The sea".into(), "The hills".into()],
            selectable_count: 1,
            votes: Vec::new(),
        });
        chat.messages.push(poll);
        let shown = |chat: &Chat| match ChatRow::new(chat, None, None, false).preview {
            Preview::Message { glyph, text, .. } => (glyph, text),
            other => panic!("not a message: {other:?}"),
        };
        let question = (
            Some(PreviewGlyph::Poll),
            "Which trail on Sunday?".to_owned(),
        );
        assert_eq!(shown(&chat), question);
        // The same from another account, which knows only a summary.
        let mut summary = Chat::new(chat.jid.clone());
        summary.newest = chat.preview_message();
        assert_eq!(shown(&summary), question);

        for (is_outgoing, glyph) in [
            (false, PreviewGlyph::MissedCall),
            (true, PreviewGlyph::VoiceCall),
        ] {
            let mut call = message(is_outgoing, "");
            call.system = Some(SystemNotice::Call(CallRecord {
                is_video: false,
                is_outgoing,
                outcome: CallOutcome::Missed,
            }));
            chat.messages.push(call);
            assert_eq!(shown(&chat).0, Some(glyph));
        }
    }

    #[test]
    fn unread_messages_for_you_mark_the_row_until_they_are_read() {
        let mut chat = chat(true);
        chat.unread_for_me = true;
        chat.unread_count = 2;
        assert!(ChatRow::new(&chat, None, None, false).for_me);
        chat.unread_count = 0;
        assert!(!ChatRow::new(&chat, None, None, false).for_me);
    }

    /// The one row where the name alone is ambiguous: a second number of
    /// yours is saved under a person's name like any other contact.
    #[test]
    fn your_own_number_is_marked_as_yours() {
        let mut chat = chat(false);
        chat.name = "Jlucaso 2".to_string();
        assert_eq!(
            ChatRow::new(&chat, None, None, true).name,
            "Jlucaso 2 (You)"
        );
        assert_eq!(ChatRow::new(&chat, None, None, false).name, "Jlucaso 2");
    }

    #[test]
    fn a_chat_with_nothing_in_it_says_so() {
        let row = ChatRow::new(&chat(false), None, None, false);
        assert_eq!(row.preview, Preview::Empty);
    }

    #[test]
    fn typing_outranks_both_the_draft_and_the_last_message() {
        let mut chat = chat(false);
        chat.messages.push(message(false, "achado n e roubado"));
        let row = ChatRow::new(&chat, Some(typing("Ana")), Some("meio escrito"), false);
        assert!(matches!(row.preview, Preview::Typing(_)));
    }

    #[test]
    fn a_draft_outranks_the_last_message() {
        let mut chat = chat(false);
        chat.messages.push(message(false, "ping"));
        let row = ChatRow::new(&chat, None, Some("meio escrito"), false);
        assert_eq!(row.preview, Preview::Draft("meio escrito".to_string()));
    }

    #[test]
    fn whitespace_only_draft_is_not_a_draft() {
        let mut chat = chat(false);
        chat.messages.push(message(false, "ping"));
        let row = ChatRow::new(&chat, None, Some("   \n "), false);
        assert!(matches!(row.preview, Preview::Message { .. }));
    }

    #[test]
    fn a_group_names_the_sender_and_a_direct_chat_does_not() {
        let mut group = chat(true);
        let mut msg = message(false, "achado n e roubado");
        msg.sender_name = Some("Ana".to_string());
        group.messages.push(msg.clone());
        let Preview::Message { prefix, .. } = ChatRow::new(&group, None, None, false).preview
        else {
            panic!("expected a message preview");
        };
        assert_eq!(prefix.as_deref(), Some("Ana"));

        let mut direct = chat(false);
        direct.messages.push(msg);
        let Preview::Message { prefix, .. } = ChatRow::new(&direct, None, None, false).preview
        else {
            panic!("expected a message preview");
        };
        assert_eq!(prefix, None, "there is only one person it could be");
    }

    #[test]
    fn our_own_last_message_carries_its_tick() {
        for expected in [
            MessageStatus::Sent,
            MessageStatus::Delivered,
            MessageStatus::Read,
            MessageStatus::Played,
        ] {
            let mut chat = chat(false);
            let mut msg = message(true, "synthetic");
            msg.status = expected;
            chat.messages.push(msg);
            let Preview::Message { status, prefix, .. } =
                ChatRow::new(&chat, None, None, false).preview
            else {
                panic!("expected a message preview");
            };
            assert_eq!(status, Some(expected));
            assert_eq!(prefix, None, "the tick already says it is ours");
        }
    }

    #[test]
    fn a_voice_note_is_named_and_timed_rather_than_bracketed() {
        let mut chat = chat(false);
        let mut msg = message(false, "");
        msg.media = Some(audio(Some(14)));
        chat.messages.push(msg);
        let Preview::Message { text, glyph, .. } = ChatRow::new(&chat, None, None, false).preview
        else {
            panic!("expected a message preview");
        };
        assert_eq!(text, "Voice message · 0:14");
        assert_eq!(glyph, Some(PreviewGlyph::Audio));
    }

    #[test]
    fn a_document_is_named_by_its_file() {
        for (name, expected) in [
            (Some("Floor plan.pdf"), "Floor plan.pdf"),
            (None, "Document"),
        ] {
            let mut chat = chat(false);
            let mut msg = message(false, "");
            msg.media = Some(MediaContent::document(
                "application/pdf".into(),
                name.map(str::to_owned),
            ));
            chat.messages.push(msg);
            let Preview::Message { text, glyph, .. } =
                ChatRow::new(&chat, None, None, false).preview
            else {
                panic!("expected a message preview");
            };
            assert_eq!(text, expected);
            assert_eq!(glyph, Some(PreviewGlyph::Document));
        }
    }

    #[test]
    fn a_caption_is_shown_instead_of_the_media_label() {
        let mut chat = chat(false);
        let mut msg = message(false, "olha isso");
        msg.media = Some(audio(Some(14)));
        chat.messages.push(msg);
        let Preview::Message { text, glyph, .. } = ChatRow::new(&chat, None, None, false).preview
        else {
            panic!("expected a message preview");
        };
        assert_eq!(text, "olha isso");
        assert_eq!(glyph, Some(PreviewGlyph::Audio), "the glyph still applies");
    }

    /// A poll is its question behind the bars, whoever asked it.
    #[test]
    fn a_poll_is_its_question_behind_its_glyph() {
        for from_me in [true, false] {
            let mut chat = chat(false);
            let mut msg = message(from_me, "");
            msg.poll = Some(velo_core::PollContent {
                question: "Which\nday?".into(),
                options: vec!["Friday".into(), "Saturday".into()],
                selectable_count: 1,
                votes: Vec::new(),
            });
            chat.messages.push(msg);
            let Preview::Message { glyph, text, .. } =
                ChatRow::new(&chat, None, None, false).preview
            else {
                panic!("expected a message preview");
            };
            assert_eq!(glyph, Some(PreviewGlyph::Poll));
            assert_eq!(text, "Which day?");
        }
    }

    #[test]
    fn a_multi_line_message_cannot_stretch_the_row() {
        let mut chat = chat(false);
        chat.messages
            .push(message(false, "line one\nline two\ttab"));
        let Preview::Message { text, .. } = ChatRow::new(&chat, None, None, false).preview else {
            panic!("expected a message preview");
        };
        assert_eq!(text, "line one line two tab");
    }

    #[test]
    fn a_pinned_chat_marks_its_row() {
        use chrono::TimeZone as _;
        let mut chat = chat(false);
        assert!(!ChatRow::new(&chat, None, None, false).pinned);
        chat.pinned_at = Some(Utc.timestamp_opt(1_700_000_000, 0).unwrap());
        assert!(ChatRow::new(&chat, None, None, false).pinned);
    }

    #[test]
    fn a_manual_unread_has_no_number_to_show() {
        let mut chat = chat(false);
        chat.manually_unread = true;
        assert_eq!(
            ChatRow::new(&chat, None, None, false).unread,
            Unread::Marked
        );

        chat.unread_count = 3;
        assert_eq!(
            ChatRow::new(&chat, None, None, false).unread,
            Unread::Count(3),
            "a real count wins over the sentinel"
        );
    }

    #[test]
    fn a_row_says_when_an_unread_message_is_for_this_account() {
        let mut group = Chat::new("group@g.us".into());
        let mut message = ChatMessage::new_incoming(
            "TAG".into(),
            "member@example.invalid".into(),
            "hello".into(),
        );
        message.for_me = Some(velo_core::ForMe::Mention);
        group.add_message(message);
        assert!(ChatRow::new(&group, None, None, false).for_me);
        // The mark makes no sound, so a muted group shows it too.
        group.muted_until = Some(DateTime::<Utc>::MAX_UTC);
        assert!(ChatRow::new(&group, None, None, false).for_me);
        group.mark_as_read();
        assert!(!ChatRow::new(&group, None, None, false).for_me);
    }

    #[test]
    fn group_and_channel_rows_have_distinct_kinds() {
        let mut group = Chat::new("group@g.us".into());
        group.is_group = true;
        let channel = Chat::new("channel@newsletter".into());

        assert_eq!(
            ChatRow::new(&group, None, None, false).kind,
            ChatKind::Group
        );
        assert_eq!(
            ChatRow::new(&channel, None, None, false).kind,
            ChatKind::Channel
        );
    }

    #[test]
    fn overlapping_names_get_stable_display_numbers() {
        let mut first = chat(true);
        first.jid = "first@g.us".into();
        let mut second = chat(true);
        second.jid = "second@g.us".into();
        let mut rows = vec![
            ChatRow::new(&first, None, None, false),
            ChatRow::new(&second, None, None, false),
        ];

        disambiguate_names(&mut rows);

        assert_eq!(rows[0].name, "Test");
        assert_eq!(rows[1].name, "Test");
        assert_eq!(
            rows[0].disambiguator,
            Some(stable_disambiguator("first@g.us"))
        );
        assert_eq!(
            rows[1].disambiguator,
            Some(stable_disambiguator("second@g.us"))
        );

        let first_id = rows[0].disambiguator.clone();
        let mut earlier = chat(true);
        earlier.jid = "earlier@g.us".into();
        rows.push(ChatRow::new(&earlier, None, None, false));
        disambiguate_names(&mut rows);
        assert_eq!(rows[0].disambiguator, first_id);
    }

    #[test]
    fn a_unique_group_name_stays_unchanged() {
        let group = chat(true);
        let mut rows = vec![ChatRow::new(&group, None, None, false)];

        disambiguate_names(&mut rows);

        assert_eq!(rows[0].name, "Test");
    }

    #[test]
    fn an_avatar_without_a_source_keeps_the_placeholder() {
        let row = ChatRow::new(&chat(false), None, None, false);
        assert_eq!(row.avatar_key, None);
    }

    #[test]
    fn an_unchanged_avatar_key_is_preserved_for_the_image_cache() {
        let mut chat = chat(false);
        chat.avatar_cache_key = Some("a-picture-1".to_string());
        let first = ChatRow::new(&chat, None, None, false);
        let second = ChatRow::new(&chat, None, None, false);
        assert_eq!(first.avatar_key, second.avatar_key);
    }

    #[test]
    fn a_changed_avatar_key_replaces_the_cached_picture() {
        let mut chat = chat(false);
        chat.avatar_cache_key = Some("a-picture-1".to_string());
        let old = ChatRow::new(&chat, None, None, false);
        chat.avatar_cache_key = Some("a-picture-2".to_string());
        let new = ChatRow::new(&chat, None, None, false);
        assert_ne!(old.avatar_key, new.avatar_key);
    }
}
