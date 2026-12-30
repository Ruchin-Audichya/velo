//! One row of a conversation.

/// What a deleted message's content reads as once it has been wiped.
pub const DELETED_PLACEHOLDER: &str = "[Message deleted]";

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::media::{MediaContent, MediaType};
use super::{fallback_sender_name, is_false};
use crate::message_status::MessageStatus;
use crate::quoted::{QuotedKind, QuotedMessage};
use crate::system_notice::SystemNotice;

/// Whether a message was passed on from another chat.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Forwarded {
    #[default]
    No,
    Yes,
    /// Through at least five chats before it came here.
    ManyTimes,
}

impl Forwarded {
    #[must_use]
    pub fn is_no(&self) -> bool {
        *self == Self::No
    }
}

/// A chat message
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    /// Unique message ID
    pub id: String,
    /// Sender identifier (JID)
    pub sender: String,
    /// Sender's display name (push name, for group chats)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_name: Option<String>,
    /// Message text content
    pub content: String,
    /// Where `content` tags somebody, as byte ranges from each `@` to the end
    /// of the name. Empty means nobody, for certain; `None` means nothing said,
    /// which leaves a front end to guess.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentions: Option<Vec<std::ops::Range<usize>>>,
    /// Whether the body is text rather than a projection of another message kind.
    #[serde(default)]
    pub is_text: bool,
    /// When the message was sent/received
    pub timestamp: DateTime<Utc>,
    /// Whether this message was sent by the current user
    pub is_from_me: bool,
    /// Whether the message has been read
    pub is_read: bool,
    /// Optional media content
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaContent>,
    /// Reactions on this message (emoji -> list of sender JIDs)
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub reactions: HashMap<String, Vec<String>>,
    /// The pictures of the reactions above that are stickers, by the same
    /// key. They carry no bytes: a front end fetches the ones it draws.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub reaction_stickers: HashMap<String, MediaContent>,
    /// How far an outgoing message got. Meaningless for an incoming one:
    /// read it through [`Self::delivery`], which returns `None` there rather
    /// than reporting our own send state for someone else's message.
    pub status: MessageStatus,
    /// The message this one replies to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted: Option<QuotedMessage>,
    /// Whether the sender took this message back.
    ///
    /// Kept as a fact rather than left implicit in the "[Message deleted]"
    /// text it produces: a tombstone is still a row, and the surfaces that
    /// have to know it is one — the status feed, which must not offer a
    /// deleted update to watch — should not have to recognise a sentence.
    #[serde(default, skip_serializing_if = "is_false")]
    pub revoked: bool,
    /// The store has accepted at least one edit to this message.
    #[serde(default, skip_serializing_if = "is_false")]
    pub edited: bool,
    /// Whether it was passed on, so nobody takes it for the sender's own words.
    #[serde(default, skip_serializing_if = "Forwarded::is_no")]
    pub forwarded: Forwarded,
    /// Whether this message is starred, as the store's `starred` column
    /// has it: a bookmark that syncs across linked devices.
    #[serde(default, skip_serializing_if = "is_false")]
    pub starred: bool,
    /// Set when nobody typed this: a call record, a group change. Such a row
    /// has no author and no ticks, and renders centred rather than as a bubble.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<SystemNotice>,
    /// A poll this message opens, if it is one, with the votes known for it.
    /// `None` on every other message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<PollContent>,
    /// Display-only template, interactive card or business response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub business: Option<crate::BusinessContent>,
    /// The place this message shares, if it shares one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<crate::LocationContent>,
    /// What the message's sender attached about a link in its text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_preview: Option<crate::LinkPreview>,
    /// The set of photos this message opens or belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<crate::AlbumPart>,
    /// Set on a group message that tags this account or answers it. Never on
    /// our own messages, and never in a direct chat, where every message is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_me: Option<crate::ForMe>,
    /// How many replies stand under this community announcement. They are not
    /// in the conversation: a front end asks for them when they are opened.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub replies: u32,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

/// What a failed message can be sent again as.
///
/// Borrowed from the message, because the common caller only wants to know
/// whether there is anything here at all.
pub enum Resend<'a> {
    Text(&'a str),
    VoiceNote(&'a MediaContent),
    Poll(&'a PollContent),
}

/// A poll a message opens: its question and its votable options.
///
/// One entry per raw creation option, in raw order: an unnamed option is an
/// empty placeholder the bubble draws nothing for and the vote refuses, so
/// named choices keep the indexes the ballot resolves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollContent {
    pub question: String,
    pub options: Vec<String>,
    /// How many options one vote may select, as the creation says it. Zero is
    /// WhatsApp's way of saying any number; see [`PollContent::choice_limit`].
    pub selectable_count: u32,
    /// Who chose what, newest vote first, one entry per person. Only votes
    /// this device has received: an empty list is "none known", not "none
    /// cast".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub votes: Vec<PollVote>,
}

/// One person's current vote in a poll. A vote taken back is not here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollVote {
    /// The voter's address, joined across a phone number and a privacy ID.
    /// Empty when `from_me`.
    pub voter: String,
    /// What the address book calls them. `None` when nothing does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// This account's own vote, from this device or any other.
    #[serde(default, skip_serializing_if = "is_false")]
    pub from_me: bool,
    /// Options chosen, by index into [`PollContent::options`], ascending.
    pub options: Vec<u32>,
    /// When they voted, where the vote said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<DateTime<Utc>>,
}

impl PollContent {
    /// How many options one vote may hold, never more than there are.
    #[must_use]
    pub fn choice_limit(&self) -> usize {
        match self.selectable_count as usize {
            0 => self.options.len(),
            limit => limit.min(self.options.len()),
        }
    }

    /// Everyone who chose this option, newest first.
    pub fn voters(&self, option: u32) -> impl Iterator<Item = &PollVote> {
        self.votes
            .iter()
            .filter(move |vote| vote.options.contains(&option))
    }

    /// The options this account's own vote holds; empty when it has none.
    #[must_use]
    pub fn own_choices(&self) -> &[u32] {
        self.votes
            .iter()
            .find(|vote| vote.from_me)
            .map(|vote| vote.options.as_slice())
            .unwrap_or_default()
    }

    /// Put this account's own vote in place of the one before it. A ballot
    /// with nothing on it takes the vote back.
    pub fn set_own_vote(&mut self, options: Vec<u32>, at: DateTime<Utc>) {
        self.votes.retain(|vote| !vote.from_me);
        if !options.is_empty() {
            self.votes.insert(
                0,
                PollVote {
                    voter: String::new(),
                    name: None,
                    from_me: true,
                    options,
                    at: Some(at),
                },
            );
        }
    }
}

/// A sender's user and server, without the device the message came from.
fn bare_address(jid: &str) -> (&str, &str) {
    let (user, server) = jid.split_once('@').unwrap_or((jid, ""));
    (user.split([':', '.']).next().unwrap_or(user), server)
}

impl ChatMessage {
    /// This message with only what one line of a list says about it: who, what
    /// kind, how long, the words and the tick.
    #[must_use]
    pub fn for_preview(&self) -> Self {
        const WORDS: usize = 200;
        Self {
            id: self.id.clone(),
            sender: self.sender.clone(),
            sender_name: self.sender_name.clone(),
            content: self.content.chars().take(WORDS).collect(),
            mentions: None,
            is_text: self.is_text,
            timestamp: self.timestamp,
            is_from_me: self.is_from_me,
            is_read: self.is_read,
            media: self.media.as_ref().map(|media| MediaContent {
                duration_secs: media.duration_secs,
                file_name: media.file_name.clone(),
                ..MediaContent::bare(media.media_type.clone())
            }),
            reactions: HashMap::new(),
            reaction_stickers: HashMap::new(),
            status: self.status,
            quoted: None,
            revoked: self.revoked,
            edited: false,
            forwarded: self.forwarded,
            starred: false,
            system: self.system.clone(),
            poll: None,
            business: None,
            location: None,
            link_preview: None,
            album: None,
            for_me: None,
            replies: 0,
        }
    }

    /// Whether `other` is this same message, delivered or hydrated again.
    ///
    /// An id is only unique per sender: in a group two members' phones can
    /// pick the same one, and the store already keys rows by sender as well.
    /// Matching on the id alone drew one bubble for both. So two copies are
    /// one message unless they plainly come from two other people: two
    /// addresses of the same kind that differ. Anything less certain merges as
    /// it always did — our own messages (an optimistic bubble has no sender
    /// yet), a missing sender, or a LID beside a phone number, which may well
    /// be one person arriving under each.
    #[must_use]
    pub fn same_message(&self, other: &ChatMessage) -> bool {
        if self.id != other.id {
            return false;
        }
        if self.is_from_me || other.is_from_me || self.sender.is_empty() || other.sender.is_empty()
        {
            return true;
        }
        let (mine, my_server) = bare_address(&self.sender);
        let (theirs, their_server) = bare_address(&other.sender);
        my_server != their_server || mine == theirs
    }

    /// Whether one person wrote both messages.
    ///
    /// The addresses alone do not say: our own row carries `"Me"` until the
    /// store hands it back under this account's address, and a member's names
    /// whichever of their devices sent it.
    #[must_use]
    pub fn same_author(&self, other: &ChatMessage) -> bool {
        self.is_from_me == other.is_from_me
            && (self.is_from_me || bare_address(&self.sender) == bare_address(&other.sender))
    }

    /// Whether somebody else wrote this, from any device of `jid`.
    #[must_use]
    pub fn is_written_by(&self, jid: &str) -> bool {
        !self.is_from_me && bare_address(&self.sender) == bare_address(jid)
    }

    /// What to draw for whoever wrote this: the name somebody has for them,
    /// or the number if nobody has one yet.
    ///
    /// The number is produced here rather than stored in `sender_name`,
    /// because that field only ever gains a value —
    /// [`Chat::update_participant`](super::Chat::update_participant) fills
    /// blanks. A row stamped with a number
    /// could never take the push name that arrives a second later, so the
    /// same person would read as a number on their reloaded bubbles and by
    /// name on their new ones.
    pub fn author_label(&self) -> std::borrow::Cow<'_, str> {
        match &self.sender_name {
            Some(name) => std::borrow::Cow::Borrowed(name),
            None => fallback_sender_name(&self.sender),
        }
    }

    /// Create a new outgoing message
    pub fn new_outgoing(id: String, content: String) -> Self {
        Self {
            id,
            sender: "Me".to_string(),
            sender_name: None,
            content,
            mentions: None,
            is_text: true,
            timestamp: crate::clock::now_utc(),
            is_from_me: true,
            is_read: false,
            media: None,
            reactions: HashMap::new(),
            reaction_stickers: HashMap::new(),
            status: MessageStatus::Pending,
            quoted: None,
            revoked: false,
            edited: false,
            forwarded: Forwarded::No,
            starred: false,
            system: None,
            poll: None,
            business: None,
            location: None,
            link_preview: None,
            album: None,
            for_me: None,
            replies: 0,
        }
    }

    /// Create a new outgoing message with media
    pub fn new_outgoing_with_media(id: String, content: String, media: MediaContent) -> Self {
        Self {
            media: Some(media),
            is_text: false,
            ..Self::new_outgoing(id, content)
        }
    }

    /// Create a new incoming message
    #[allow(dead_code)]
    pub fn new_incoming(id: String, sender: String, content: String) -> Self {
        Self {
            id,
            sender,
            sender_name: None,
            content,
            mentions: None,
            is_text: true,
            timestamp: crate::clock::now_utc(),
            is_from_me: false,
            is_read: false,
            media: None,
            reactions: HashMap::new(),
            reaction_stickers: HashMap::new(),
            status: MessageStatus::default(),
            quoted: None,
            revoked: false,
            edited: false,
            forwarded: Forwarded::No,
            starred: false,
            system: None,
            poll: None,
            business: None,
            location: None,
            link_preview: None,
            album: None,
            for_me: None,
            replies: 0,
        }
    }

    /// How far this message got, or `None` when it is not ours to report.
    pub fn delivery(&self) -> Option<MessageStatus> {
        self.is_from_me.then_some(self.status)
    }

    /// The ticks to draw, given whether this conversation is with your own
    /// number.
    ///
    /// A message to yourself has been read by the only person who could read
    /// it, and every WhatsApp client shows it as read the moment it lands. No
    /// receipt ever arrives to say so — the peer that would send one is this
    /// account — so a status derived from receipts alone sits on one grey tick
    /// for good. The rule lives here rather than in a renderer because the
    /// timeline and the chat list both draw those ticks and would otherwise
    /// have to agree by hand.
    pub fn delivery_in(&self, is_self_chat: bool) -> Option<MessageStatus> {
        let status = self.delivery()?;
        // Not a blanket promotion: a send that is still pending or has failed
        // says something true about this device, and claiming it was read
        // would be a lie about a message that never left.
        if is_self_chat && status.has_left_this_device() {
            return Some(MessageStatus::Read);
        }
        Some(status)
    }

    /// Whether the send failed, which is what the bubble draws in red.
    pub fn is_failed(&self) -> bool {
        self.is_from_me && self.status.is_failed()
    }

    /// Deleted by its sender, with its content kept on this computer.
    pub fn kept_after_delete(&self) -> bool {
        self.revoked
            && (self.media.is_some()
                || (!self.content.is_empty() && self.content != DELETED_PLACEHOLDER))
    }

    /// Apply an accepted edit. The people the message tagged stay tagged
    /// where their names are still in it.
    pub fn apply_edit(&mut self, text: String) {
        if let Some(mentions) = &mut self.mentions {
            let names: Vec<&str> = mentions
                .iter()
                .filter_map(|span| self.content.get(span.start + 1..span.end))
                .collect();
            let kept = crate::find_named(&text, &names);
            *mentions = kept.into_iter().map(|(span, _)| span).collect();
        }
        self.content = text;
        self.edited = true;
    }

    /// What a reply to this message quotes: one text and its kind.
    ///
    /// The text is empty only where the kind says it all, as for a photo
    /// without a caption.
    pub fn quoted_body(&self) -> (String, Option<QuotedKind>) {
        let kind = if self.poll.is_some() {
            Some(QuotedKind::Poll)
        } else {
            self.media
                .as_ref()
                .and_then(|media| QuotedKind::of(&media.media_type))
        };
        // A poll of our own and a business card keep their words beside the
        // content rather than in it.
        let text = if !self.content.trim().is_empty() {
            self.content.clone()
        } else if let Some(poll) = &self.poll {
            poll.question.clone()
        } else if let Some(business) = &self.business {
            business.summary()
        } else {
            String::new()
        };
        (text, kind)
    }

    /// Apply an accepted deletion without retaining displayable original content.
    pub fn mark_revoked(&mut self) {
        self.revoked = true;
        self.content = DELETED_PLACEHOLDER.into();
        self.mentions = None;
        self.media = None;
        self.quoted = None;
        self.poll = None;
        self.business = None;
        self.location = None;
        self.link_preview = None;
        self.album = None;
    }

    /// What sending this again would put on the wire, if anything.
    ///
    /// One question with one answer, asked by the bubble to decide whether to
    /// offer a retry and by the retry to decide what to send. They were two
    /// separate conditions — "did it fail" and "is there text or opus here" —
    /// so a failed message with neither drew a control that answered a click
    /// with nothing. Text, voice notes and polls are what this client composes,
    /// and therefore what it can compose a second time.
    pub fn resend(&self) -> Option<Resend<'_>> {
        if !self.is_failed() {
            return None;
        }
        if let Some(poll) = &self.poll {
            return Some(Resend::Poll(poll));
        }
        // Text only where there is nothing else: a captioned photo carries
        // its caption as its content, and retrying that as a plain-text
        // message would send the caption without the file. Failed media has
        // no resendable form here — the echo of a video holds no bytes — so
        // it offers no retry rather than a wrong one.
        if self.is_text
            && self.business.is_none()
            && self.media.is_none()
            && !self.content.is_empty()
        {
            return Some(Resend::Text(&self.content));
        }
        // A voice note has no text and is not therefore beyond recovery: the
        // failed bubble still holds the encoded opus, its length and its
        // waveform, which is everything the send needs.
        self.media
            .as_ref()
            .filter(|media| media.media_type == MediaType::Audio && !media.data.is_empty())
            .map(Resend::VoiceNote)
    }

    /// Get the preview text for chat list display.
    ///
    /// Returns:
    /// - For text-only messages: the message content
    /// - For media messages: "[MediaType] caption" or just "[MediaType]"
    pub fn preview_text(&self) -> String {
        if let Some(business) = &self.business {
            if !self.content.is_empty() {
                return self.content.clone();
            }
            return business.summary();
        }
        if let Some(poll) = &self.poll {
            return format!("\u{1f4ca} {}", poll.question);
        }
        if self.location.is_some() {
            return format!("\u{1f4cd} {}", self.content.replace('\n', ", "));
        }
        if let Some(media) = &self.media {
            let label = media.media_type.display_label();
            // Check caption first, then fall back to content
            let caption = media
                .caption
                .as_ref()
                .filter(|c| !c.is_empty())
                .or_else(|| Some(&self.content).filter(|c| !c.is_empty()));

            if let Some(text) = caption {
                format!("{} {}", label, text)
            } else {
                label.to_string()
            }
        } else {
            self.content.clone()
        }
    }

    /// Create a message with media content
    #[allow(dead_code)]
    pub fn with_media(mut self, media: MediaContent) -> Self {
        // Use caption as content if available
        if let Some(caption) = &media.caption
            && !caption.is_empty()
        {
            self.content = caption.clone();
            self.mentions = None;
        }
        self.media = Some(media);
        self
    }
}

/// An incoming row at a known second, for the tests in this crate that care
/// about where a message lands rather than what is in it.
///
/// Here rather than in each test module: ordering, hydration and reactions are
/// tested in three files and all three want the same row.
#[cfg(test)]
pub(super) fn make_message(id: &str, timestamp_secs: i64) -> ChatMessage {
    use chrono::TimeZone;

    ChatMessage {
        timestamp: Utc.timestamp_opt(timestamp_secs, 0).unwrap(),
        ..ChatMessage::new_incoming(id.to_string(), "test".to_string(), format!("Message {id}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_cross_the_wire_and_older_messages_still_decode() {
        let mut message = ChatMessage::new_outgoing("m".into(), "oi @Ana Maria".into());
        let plain = serde_json::to_value(&message).unwrap();
        assert!(plain.get("mentions").is_none());
        assert_eq!(
            serde_json::from_value::<ChatMessage>(plain).unwrap(),
            message
        );
        for known in [Vec::new(), std::iter::once(3..13).collect()] {
            message.mentions = Some(known);
            let wire = serde_json::to_string(&message).unwrap();
            assert_eq!(serde_json::from_str::<ChatMessage>(&wire).unwrap(), message);
        }
    }

    #[test]
    fn an_edit_keeps_the_tags_whose_names_are_left() {
        let mut message = ChatMessage::new_outgoing("m".into(), "@Ana Maria @Beto".into());
        message.mentions = Some(vec![0..10, 11..16]);
        message.apply_edit("hey @Ana Maria, @noon".into());
        assert!(message.edited);
        let tags: Vec<_> = message
            .mentions
            .iter()
            .flatten()
            .map(|span| &message.content[span.clone()])
            .collect();
        assert_eq!(tags, ["@Ana Maria"]);
    }

    #[test]
    fn a_failed_display_projection_is_not_sent_again_as_plain_text() {
        let mut message =
            ChatMessage::new_outgoing("pack".into(), "Sticker pack\nExample pack".into());
        message.status = MessageStatus::Failed;
        message.is_text = false;
        assert!(message.resend().is_none());
    }

    /// A message to your own number has been read by the only person who could
    /// read it, and no receipt will ever say so — the peer that would send one
    /// is this account. Left to receipts alone the bubble sat on one grey tick
    /// for good.
    #[test]
    fn a_message_to_yourself_is_read_the_moment_it_lands() {
        let mut message = ChatMessage::new_outgoing("m".into(), "hi".into());
        message.status = MessageStatus::Sent;

        assert_eq!(message.delivery_in(false), Some(MessageStatus::Sent));
        assert_eq!(message.delivery_in(true), Some(MessageStatus::Read));
    }

    /// Not a blanket promotion: a send still queued, or one that failed, says
    /// something true about this device. Calling it read would claim a message
    /// was seen that never left.
    #[test]
    fn a_send_that_never_left_is_not_read_even_in_your_own_chat() {
        for status in [MessageStatus::Pending, MessageStatus::Failed] {
            let mut message = ChatMessage::new_outgoing("m".into(), "hi".into());
            message.status = status;
            assert_eq!(message.delivery_in(true), Some(status), "for {status:?}");
        }
    }

    /// A person nobody has named is still somebody. The number is drawn, not
    /// stored: the stored field only ever gains a value, so a row stamped
    /// with a number could never take the name that arrives after it.
    #[test]
    fn an_unnamed_author_is_drawn_as_their_number() {
        let mut message =
            ChatMessage::new_incoming("m".into(), "12025550143@s.whatsapp.net".into(), "hi".into());
        assert_eq!(message.author_label(), "+12025550143");

        message.sender_name = Some("Ana".into());
        assert_eq!(message.author_label(), "Ana");
    }

    /// A poll reads as its question in the list, marked as a poll so it
    /// does not pass for something somebody typed.
    #[test]
    fn a_poll_previews_as_its_question() {
        let mut message =
            ChatMessage::new_incoming("m".into(), "a@s.whatsapp.net".into(), String::new());
        message.poll = Some(PollContent {
            question: "Onde jantamos?".into(),
            options: vec!["Centro".into(), "Praia".into()],
            selectable_count: 1,
            votes: Vec::new(),
        });
        assert_eq!(message.preview_text(), "\u{1f4ca} Onde jantamos?");
    }

    /// A poll written before votes were carried still loads, and one with no
    /// votes is still written the way it was.
    #[test]
    fn a_poll_without_votes_keeps_its_old_shape() {
        let old = r#"{"question":"Onde?","options":["Centro","Praia"],"selectable_count":1}"#;
        let poll: PollContent = serde_json::from_str(old).unwrap();
        assert!(poll.votes.is_empty());
        assert!(poll.own_choices().is_empty());
        assert_eq!(serde_json::to_string(&poll).unwrap(), old);
    }

    #[test]
    fn a_poll_that_names_no_limit_takes_every_option() {
        let mut poll = PollContent {
            question: "Quando?".into(),
            options: vec!["Sexta".into(), "Domingo".into(), "Segunda".into()],
            selectable_count: 0,
            votes: Vec::new(),
        };
        assert_eq!(poll.choice_limit(), 3);
        poll.selectable_count = 2;
        assert_eq!(poll.choice_limit(), 2);
        poll.selectable_count = 9;
        assert_eq!(poll.choice_limit(), 3);
    }

    /// Their message in your own chat is not yours to have ticks on at all.
    #[test]
    fn an_incoming_message_has_no_ticks_in_any_chat() {
        let mut message = ChatMessage::new_outgoing("m".into(), "hi".into());
        message.is_from_me = false;
        assert_eq!(message.delivery_in(true), None);
    }

    /// A failed captioned photo offers no text retry: its caption rides as
    /// the content, and retrying that would send the caption as a new
    /// plain-text message while the file stays unsent. Failed media has no
    /// resendable form, so no retry is offered rather than a wrong one —
    /// while a failed text still retries, and a failed voice note still
    /// carries its opus.
    #[test]
    fn a_failed_captioned_photo_is_not_retried_as_text() {
        use std::sync::Arc;

        let media = MediaContent::image(Arc::new(b"bytes".to_vec()), "image/png".into(), false);
        let mut photo =
            ChatMessage::new_outgoing_with_media("m".into(), "olha a foto".into(), media);
        photo.status = MessageStatus::Failed;
        assert!(photo.resend().is_none());

        let mut text = ChatMessage::new_outgoing("m".into(), "hi".into());
        text.status = MessageStatus::Failed;
        assert!(matches!(text.resend(), Some(Resend::Text("hi"))));
    }

    /// A poll that was not sent still has its question and its answers.
    #[test]
    fn a_failed_poll_can_be_sent_again() {
        let mut message = ChatMessage::new_outgoing("m".into(), String::new());
        message.poll = Some(PollContent {
            question: "Which day?".into(),
            options: vec!["Friday".into(), "Saturday".into()],
            selectable_count: 1,
            votes: Vec::new(),
        });
        assert!(message.resend().is_none(), "still on its way");
        message.status = MessageStatus::Failed;
        assert!(matches!(
            message.resend(),
            Some(Resend::Poll(poll)) if poll.question == "Which day?"
        ));
    }
}
