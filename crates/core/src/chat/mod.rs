//! Chat and message state structures
//!
//! Split by what the pieces are about rather than by type: the conversation
//! and the names in it here, one row in [`message`], the media hanging off a
//! row in [`media`], reactions in [`reactions`], in [`merge`] the rules for
//! folding arriving traffic and hydrated history into a timeline, and in
//! [`retain`] what a conversation lets go of when it is holding too much.

mod group_hierarchy;
mod media;
mod merge;
mod message;
mod reactions;
mod retain;

pub use group_hierarchy::{GroupHierarchy, SubgroupKind};
pub use media::{
    DownloadableMedia, MAX_PAGE_PICTURE_BYTES, MediaContent, MediaType, OutgoingMedia,
    download_cache_key,
};
pub use message::{ChatMessage, DELETED_PLACEHOLDER, Forwarded, PollContent, PollVote, Resend};
pub use reactions::{is_sticker_reaction, reaction_text, sticker_reaction};
pub use retain::ReleasedMedia;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use wacore_binary::jid::{Jid, JidExt};

use crate::quoted::{QuotedKind, QuotedMessage};

pub fn fallback_chat_name(jid: &Jid) -> String {
    if jid.is_status_broadcast() {
        "Status".to_string()
    } else if jid.is_group() {
        "Group name unavailable".to_string()
    } else if jid.is_broadcast_list() {
        "Broadcast list".to_string()
    } else if jid.is_newsletter() {
        "Channel".to_string()
    } else if jid.server.is_lid_family() {
        "Unknown contact".to_string()
    } else if jid.server.is_pn_family() && jid.user_base().chars().all(|c| c.is_ascii_digit()) {
        format!("+{}", jid.user_base())
    } else {
        "Unknown chat".to_string()
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::{Chat, fallback_chat_name, is_phone_label, outranks_label};

    const LID: &str = "111000011112222@lid";

    #[test]
    fn a_number_is_recognised_and_never_outranks_a_name() {
        assert!(is_phone_label("+559900000001"));
        assert!(is_phone_label("+55 99 0000-0001"));
        assert!(!is_phone_label("Ana"));
        assert!(!is_phone_label("+1"));
        assert!(!is_phone_label(
            "+55 \u{b7}\u{b7} \u{b7}\u{b7}\u{b7}\u{b7} 43210"
        ));
        assert!(outranks_label("+559900000001", None));
        assert!(outranks_label("Ana", Some("+559900000001")));
        assert!(outranks_label("Ana Maria", Some("Ana")));
        assert!(!outranks_label("+559900000001", Some("Ana")));
    }

    #[test]
    fn a_number_holds_a_privacy_id_row_until_a_name_arrives() {
        let mut chat = Chat::new("120363000000000001@g.us".into());
        chat.add_message(crate::fixtures::message("one", LID, "oi"));
        chat.update_participant(LID.into(), "+559900000001".into());
        assert_eq!(chat.messages[0].author_label(), "+559900000001");

        chat.update_participant(LID.into(), "Ana".into());
        assert_eq!(chat.messages[0].author_label(), "Ana");

        chat.update_participant(LID.into(), "+559900000001".into());
        assert_eq!(chat.messages[0].author_label(), "Ana");
        assert_eq!(chat.participant_name(LID), Some("Ana"));

        // A reload that only knows the number must not undo the name either.
        let mut reloaded = chat.messages[0].clone();
        reloaded.sender_name = Some("+559900000001".into());
        chat.add_message(reloaded);
        assert_eq!(chat.messages[0].author_label(), "Ana");
    }

    #[test]
    fn group_without_recoverable_subject_has_an_honest_label() {
        let group = "120363000000000001@g.us".parse().expect("synthetic group");
        assert_eq!(fallback_chat_name(&group), "Group name unavailable");
    }
}

/// What to call whoever is at `sender` when nobody has a name for them.
///
/// The number where the address carries one, the generic label otherwise,
/// and the string itself when it is not an address at all. Every surface
/// that draws an unnamed author goes through this — a bubble, the bar above
/// a reply — so the same stranger cannot be a number in one and "Unknown
/// contact" in the other.
pub fn fallback_sender_name(sender: &str) -> std::borrow::Cow<'_, str> {
    match sender.parse::<Jid>() {
        Ok(jid) => std::borrow::Cow::Owned(fallback_chat_name(&jid)),
        Err(_) => std::borrow::Cow::Borrowed(sender),
    }
}

/// Whether a label is a bare number rather than something a person is called.
///
/// A row whose sender is a privacy ID is labelled with the number behind it
/// when nobody has a name for them, because the address alone cannot produce
/// that number. The label has to stay recognisable as the last resort it is,
/// so the first real name to arrive replaces it.
pub fn is_phone_label(label: &str) -> bool {
    label.strip_prefix('+').is_some_and(|rest| {
        rest.bytes().filter(u8::is_ascii_digit).count() >= 5
            && rest
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b' ' | b'-' | b'(' | b')'))
    })
}

/// Whether `offered` should replace `current` as what to call somebody.
///
/// Anything beats nothing, a name beats a number, and a number never beats a
/// name.
pub fn outranks_label(offered: &str, current: Option<&str>) -> bool {
    current.is_none_or(|current| {
        current.is_empty() || !is_phone_label(offered) || is_phone_label(current)
    })
}

/// The address every status update is addressed to.
pub const STATUS_BROADCAST_JID: &str = "status@broadcast";

/// Whether `jid` is the status broadcast.
///
/// A string compare rather than a parse: the address is a single fixed
/// constant, and both chat constructors are on paths that otherwise never
/// need a parsed JID.
fn is_status_jid(jid: &str) -> bool {
    jid == STATUS_BROADCAST_JID
}

/// A field whose absence means what its default does.
///
/// Paired with `#[serde(default)]` on the way back in, which is what makes
/// leaving it out safe: the reader fills in the same value the writer skipped.
/// A history load is a hundred chats of fifty rows and most of those fields
/// are empty on most of them, so what is skipped is about a third of the
/// frame — bytes to write, bytes to read, and two passes of serde over both.
fn is_false(value: &bool) -> bool {
    !*value
}

/// A chat/conversation
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chat {
    /// JID (Jabber ID) - unique identifier
    pub jid: String,
    /// Display name
    pub name: String,
    /// Fallback < history < live push name < address-book contact.
    pub(crate) name_priority: u8,
    /// Last message preview
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_message: Option<String>,
    /// Time of last message
    pub last_message_time: Option<DateTime<Utc>>,
    /// Number of unread messages
    pub unread_count: u32,
    /// Manually marked unread (WA's `-1` sentinel): badge without a count.
    pub manually_unread: bool,
    /// Whether one of the unread messages tags this account or answers it.
    /// Only ever set on a group; the store owns it, like the count.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unread_for_me: bool,
    /// When this chat was pinned, if it is. Pinned chats sort above the rest
    /// of the list; the store owns the timestamp and hydration restores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<DateTime<Utc>>,
    /// Message id, preview and expiry for protocol-confirmed pins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned_messages: Vec<(String, String, i64)>,
    /// Until when desktop alerts for this conversation are muted.
    /// `DateTime::MAX_UTC` represents a mute without expiry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted_until: Option<DateTime<Utc>>,
    /// Whether WhatsApp keeps this conversation in the archived list.
    /// Store hydration is authoritative for this value.
    #[serde(default, skip_serializing_if = "is_false")]
    pub archived: bool,
    /// Whether this is a group chat
    pub is_group: bool,
    /// The server-reported community relationship, if it is known.
    ///
    /// `None` means metadata has not established the relationship yet; it is
    /// not an assertion that this is a standalone group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_hierarchy: Option<GroupHierarchy>,
    /// Whether this is the status broadcast.
    ///
    /// Not a conversation: nothing is addressed to it and nothing is replied
    /// to in it — every message is one contact's status update, and the whole
    /// thing belongs on its own screen rather than in a list of people to
    /// talk to.
    #[serde(default)]
    pub is_status: bool,
    /// Who the account muted on the status screen, by every identity each of
    /// them may post under. Only filled for the status broadcast; the store
    /// owns the list and hydration restores it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status_muted_authors: Vec<String>,
    /// WhatsApp's own id for the current picture.
    ///
    /// This is what a conditional lookup compares against, and what the local
    /// cache key is derived from. Kept apart from the cache key so neither has
    /// to be decoded back out of the other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_picture_id: Option<String>,
    /// The daemon media cache key holding the picture's bytes.
    ///
    /// Deterministic in `(jid, avatar_picture_id)`. `Some` does not promise
    /// the bytes are still on disk; a reader asks the cache, and a miss is a
    /// refresh rather than a broken avatar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_cache_key: Option<String>,
    /// Whether this chat has a resolved picture, either from a durable
    /// descriptor or from a metadata refresh.
    #[serde(default, skip_serializing_if = "is_false")]
    pub avatar_loaded: bool,
    /// A live picture event outranks a hydration captured before it. Local
    /// state only: a restarted front end restores the durable descriptor.
    #[serde(skip)]
    pub avatar_live: bool,
    /// Participant names in group chats (sender JID -> display name)
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub participants: HashMap<String, String>,
    /// Messages in this chat
    pub messages: Vec<ChatMessage>,
    /// The newest message as a row draws it, for a chat known only by its
    /// summary. Never part of the timeline: it carries no media and no quote.
    #[serde(skip)]
    pub newest: Option<Box<ChatMessage>>,
    /// Whether the durable store has ever handed us this chat. Live-created
    /// chats (incoming message before its store row commits — e.g. the
    /// initial-pairing window) stay `false` until a history load adopts them,
    /// so a complete-but-still-empty store load must not prune them; a chat
    /// the store DID originate and no longer returns from the relevant list
    /// may be pruned by the front end.
    pub(crate) from_store: bool,
    /// Whether `messages` is everything the store holds for this chat: the
    /// store returned fewer rows than were asked for. Only then can a row
    /// the front end holds and this load lacks be known to be gone — cleared
    /// or deleted on the phone — rather than merely older than the page.
    /// `false` says nothing: a page that came back full, or a sidebar row
    /// that carried no messages at all.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub history_complete: bool,
}

impl Chat {
    /// Create a new chat from a JID
    pub fn new(jid: String) -> Self {
        let name = jid
            .parse::<Jid>()
            .map(|jid| fallback_chat_name(&jid))
            .unwrap_or_else(|_| "Unknown chat".to_string());
        // Priority 0: a name nobody chose, which anything else outranks.
        Self::with_name_priority(jid, name, 0)
    }

    /// Create a new chat with a custom name
    #[allow(dead_code)]
    pub fn with_name(jid: String, name: String) -> Self {
        Self::with_name_priority(jid, name, 2)
    }

    /// Whether this chat was hydrated from the persistent store rather than
    /// created by live traffic. Only a store-originated chat may be pruned
    /// when a complete load stops returning it.
    pub fn is_from_store(&self) -> bool {
        self.from_store
    }

    /// Build a chat hydrated from the persistent store.
    ///
    /// Distinct from [`with_name`](Self::with_name) because the resulting chat
    /// carries the store origin: a later complete load that no longer returns
    /// this JID is allowed to prune it, which must never happen to a chat that
    /// only ever existed as live traffic.
    pub fn from_store(jid: String, name: String, name_priority: u8) -> Self {
        Self {
            from_store: true,
            ..Self::with_name_priority(jid, name, name_priority)
        }
    }

    pub fn with_name_priority(jid: String, name: String, name_priority: u8) -> Self {
        let is_group = jid.contains("@g.us");
        let is_status = is_status_jid(&jid);

        Self {
            jid,
            name,
            name_priority,
            last_message: None,
            last_message_time: None,
            unread_count: 0,
            manually_unread: false,
            unread_for_me: false,
            pinned_at: None,
            pinned_messages: Vec::new(),
            muted_until: None,
            archived: false,
            is_group,
            group_hierarchy: None,
            is_status,
            status_muted_authors: Vec::new(),
            avatar_picture_id: None,
            avatar_cache_key: None,
            avatar_loaded: false,
            avatar_live: false,
            participants: HashMap::new(),
            messages: Vec::new(),
            newest: None,
            from_store: false,
            history_complete: false,
        }
    }

    /// Record live metadata without blanking a picture while bytes load.
    pub fn resolve_avatar(&mut self, picture_id: Option<String>) {
        self.avatar_live = true;
        self.avatar_picture_id = picture_id;
    }

    /// Install bytes, or apply an authoritative removal after its commit.
    pub fn ready_avatar(&mut self, key: String) {
        self.avatar_live = true;
        self.avatar_cache_key = (!key.is_empty()).then_some(key);
        self.avatar_loaded = self.avatar_cache_key.is_some();
        if !self.avatar_loaded {
            self.avatar_picture_id = None;
        }
    }

    /// Adopt `name` only when it comes from a higher-priority source than the
    /// one already stored. Front ends and the session layer both learn names
    /// from several sources (history, pushname, group metadata) whose
    /// precedence must not depend on arrival order.
    pub fn set_name_if_better(&mut self, name: String, priority: u8) {
        if priority > self.name_priority {
            self.name = name;
            self.name_priority = priority;
        }
    }

    /// Like [`set_name_if_better`](Self::set_name_if_better), but a same-priority
    /// name wins. Used where the newer value from an equally trusted source is
    /// the more current one.
    pub fn set_name_if_not_worse(&mut self, name: String, priority: u8) {
        if priority >= self.name_priority {
            self.name = name;
            self.name_priority = priority;
        }
    }

    /// Learn what to call a participant, and say it everywhere this chat
    /// already names them.
    ///
    /// The one place a name enters a conversation, which is what keeps the
    /// bubble, the quote bar above it and the row in the list from drifting
    /// apart: a name that arrives late is written onto the rows that were
    /// waiting for it rather than left to whichever surface happens to
    /// consult the participant map. Both back-fills only fill blanks — a row
    /// that already carries a name was named by the same resolver and is not
    /// improved by a second answer. A bare number is the exception: it stands
    /// in for a name, so a name replaces it, and it never replaces a name.
    pub fn update_participant(&mut self, jid: String, name: String) {
        if !outranks_label(&name, self.participant_name(&jid)) {
            return;
        }
        let waiting = |label: &str| label.is_empty() || is_phone_label(label);
        for message in &mut self.messages {
            if let Some(quoted) = message.quoted.as_mut()
                && waiting(&quoted.sender_name)
                && quoted.sender == jid
            {
                quoted.sender_name.clone_from(&name);
            }
            if message.sender_name.as_deref().is_none_or(waiting)
                && !message.is_from_me
                && message.sender == jid
            {
                message.sender_name = Some(name.clone());
            }
        }
        self.participants.insert(jid, name);
    }

    /// What to call whoever wrote `message`, in this chat.
    ///
    /// Every surface that names an author asks this, so a bubble, the list's
    /// preview prefix and a reply bar cannot answer differently: the name the
    /// message arrived under, then the participant map, and `None` when
    /// nobody here knows. What to draw instead of `None` is the caller's —
    /// the list says nothing, the reply bar names the chat.
    pub fn author_name<'a>(&'a self, message: &'a ChatMessage) -> Option<&'a str> {
        message
            .sender_name
            .as_deref()
            .or_else(|| self.participant_name(&message.sender))
    }

    /// The message a list row describes: the newest one held, or the summary's
    /// when that is newer or all there is.
    pub fn row_message(&self) -> Option<&ChatMessage> {
        match (self.messages.last(), self.newest.as_deref()) {
            (Some(held), Some(newest)) if newest.timestamp > held.timestamp => Some(newest),
            (Some(held), _) => Some(held),
            (None, newest) => newest,
        }
    }

    /// [`Self::row_message`], small enough to travel with a summary.
    pub fn preview_message(&self) -> Option<Box<ChatMessage>> {
        self.row_message().map(|message| {
            let mut preview = message.for_preview();
            preview.sender_name = self.author_name(message).map(str::to_owned);
            Box::new(preview)
        })
    }

    /// Take a newer summary of this chat, keeping the timeline already held
    /// for as long as it agrees.
    ///
    /// Nobody tells a list that only follows summaries which message was
    /// edited or deleted, so a timeline that says otherwise is let go of
    /// rather than shown: opening the chat reads it again.
    pub fn follow_summary(&mut self, mut summary: Chat) {
        match summary.newest.as_deref() {
            Some(newest) => {
                while self.messages.last().is_some_and(|held| {
                    held.timestamp >= newest.timestamp && !held.same_message(newest)
                }) {
                    self.messages.pop();
                }
                if let Some(held) = self.messages.last_mut()
                    && held.same_message(newest)
                {
                    let shown = held.for_preview();
                    if shown.content == newest.content && shown.revoked == newest.revoked {
                        held.status = newest.status;
                    } else {
                        self.messages.clear();
                    }
                }
            }
            None if summary.last_message.is_none() => self.messages.clear(),
            None => {}
        }
        if self.messages.is_empty() {
            self.history_complete = false;
        }
        summary.messages = std::mem::take(&mut self.messages);
        summary.participants = std::mem::take(&mut self.participants);
        summary.history_complete = self.history_complete;
        summary.name_priority = self.name_priority;
        if summary.avatar_cache_key == self.avatar_cache_key {
            summary.avatar_picture_id = self.avatar_picture_id.take();
        }
        *self = summary;
    }

    /// What this chat calls whoever is at `jid`, if it knows.
    pub fn participant_name(&self, jid: &str) -> Option<&str> {
        self.participants.get(jid).map(String::as_str)
    }

    /// Give a reply's quote bar the name of whoever it is answering, and the
    /// original's own words where the envelope left them out.
    ///
    /// The envelope carries the quoted author's JID and never their push
    /// name, so this is the only place the two meet: the chat holds the
    /// participant map, and its own name is the answer in a 1:1 where there
    /// is no map to hold.
    fn name_quoted_author(&self, message: &mut ChatMessage) {
        let Some(quoted) = message.quoted.as_mut() else {
            return;
        };
        self.place_quote(quoted);
        if quoted.sender_name.is_empty()
            && let Some(name) = self.quoted_author(quoted)
        {
            quoted.sender_name = name;
        }
        if let Some((preview, kind)) = self.quoted_original(quoted) {
            quoted.preview = preview;
            quoted.kind = kind;
        }
        if let Some(link) = self.quoted_link(quoted) {
            quoted.media.fill_from(link);
        }
    }

    /// What the loaded original says of its link, for a quote of a text that
    /// came without it.
    fn quoted_link(&self, quoted: &QuotedMessage) -> Option<crate::QuotedMedia> {
        if quoted.kind.is_some() || quoted.media.link_title.is_some() {
            return None;
        }
        let original = self
            .messages
            .iter()
            .find(|message| message.id == quoted.message_id && !message.revoked)?;
        let preview = original.link_preview.as_ref()?;
        Some(crate::QuotedMedia::of_link(preview, &original.content))
    }

    /// Some apps name the group in every quote inside it. Only another chat
    /// than this one is worth saying.
    fn place_quote(&self, quoted: &mut QuotedMessage) {
        quoted.from_chat.take_if(|chat| *chat == self.jid);
    }

    /// What the loaded original says, for a quote that says nothing itself.
    fn quoted_original(&self, quoted: &QuotedMessage) -> Option<(String, Option<QuotedKind>)> {
        if !quoted.lacks_original() {
            return None;
        }
        self.messages
            .iter()
            .find(|message| message.id == quoted.message_id)
            .map(|message| {
                let (preview, kind) = message.quoted_body();
                (preview, kind.or(quoted.kind))
            })
    }

    /// Give every loaded reply the name of whoever it is answering.
    ///
    /// A page of hydrated history is assigned wholesale rather than added a
    /// row at a time, so the naming [`add_message`](Self::add_message) does
    /// per row has to be run over the page afterwards — without it every
    /// reloaded reply drew the generic "Message" where an author belonged.
    pub fn name_quoted_authors(&mut self) {
        let jid = &self.jid;
        for quoted in self.messages.iter_mut().filter_map(|m| m.quoted.as_mut()) {
            quoted.from_chat.take_if(|chat| *chat == *jid);
        }
        // Resolved against the whole page first: the answer for one row can
        // come from another row, and both borrows cannot be held at once.
        let resolved: Vec<_> = self
            .messages
            .iter()
            .map(|message| {
                let quoted = message.quoted.as_ref()?;
                let name = quoted
                    .sender_name
                    .is_empty()
                    .then(|| self.quoted_author(quoted))
                    .flatten();
                Some((name, self.quoted_original(quoted), self.quoted_link(quoted)))
            })
            .collect();
        for (message, resolved) in self.messages.iter_mut().zip(resolved) {
            if let Some(quoted) = message.quoted.as_mut()
                && let Some((name, original, link)) = resolved
            {
                if let Some(name) = name {
                    quoted.sender_name = name;
                }
                if let Some((preview, kind)) = original {
                    quoted.preview = preview;
                    quoted.kind = kind;
                }
                if let Some(link) = link {
                    quoted.media.fill_from(link);
                }
            }
        }
    }

    /// Who wrote the message a quote is quoting, as far as this chat knows.
    fn quoted_author(&self, quoted: &QuotedMessage) -> Option<String> {
        // The original is often still loaded, and it is the better answer:
        // it knows whether the reader wrote it, and carries the name it was
        // received under.
        if let Some(original) = self
            .messages
            .iter()
            .find(|message| message.id == quoted.message_id)
        {
            if original.is_from_me {
                return Some("You".to_string());
            }
            // The same question a bubble asks, so the two cannot answer
            // differently about the same row.
            if let Some(name) = self.author_name(original) {
                return Some(name.to_string());
            }
        }
        // No participant on the envelope and no loaded original: nobody here
        // knows who wrote it. Naming the chat would be a guess, and in a 1:1
        // it is wrong exactly when the reader quoted themselves — the quote
        // bar falls back to its own generic label instead.
        if quoted.sender.is_empty() {
            return None;
        }
        if let Some(name) = self.participant_name(&quoted.sender) {
            Some(name.to_string())
        } else if !self.is_group {
            Some(self.name.clone())
        } else {
            // Better than "Message": a number is at least *someone*, and the
            // real name replaces it as soon as a push name arrives. Drawn
            // from the same helper an unnamed bubble uses, so a stranger
            // reads the same way in both.
            Some(fallback_sender_name(&quoted.sender).into_owned())
        }
    }

    /// Get the initial letter for avatar display
    #[allow(dead_code)]
    pub fn initial(&self) -> char {
        self.name.chars().next().unwrap_or('?')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One person, one name. The bug: the same participant was "Eu" on their
    /// bubbles and "jlucaso" in the typing line, because the two surfaces
    /// asked different sources. Everything that names an author asks here.
    #[test]
    fn every_surface_names_an_author_the_same_way() {
        let mut chat = Chat::new("120363000000000001@g.us".to_string());
        chat.is_group = true;

        let mut named = ChatMessage::new_incoming("m1".into(), "a@lid".into(), "ping".into());
        named.sender_name = Some("Eu".into());
        let anonymous = ChatMessage::new_incoming("m2".into(), "a@lid".into(), "pong".into());

        assert_eq!(chat.author_name(&named), Some("Eu"));
        assert_eq!(chat.author_name(&anonymous), None, "nobody here knows yet");

        chat.update_participant("a@lid".into(), "Eu".into());
        assert_eq!(chat.author_name(&anonymous), Some("Eu"));
        assert_eq!(chat.participant_name("a@lid"), Some("Eu"));
        assert_eq!(chat.participant_name("b@lid"), None);
    }

    /// A name that arrives after the rows it belongs to is written onto them,
    /// so a bubble and the list row above it cannot disagree about who spoke.
    #[test]
    fn a_name_learned_late_reaches_the_rows_that_were_waiting() {
        let mut chat = Chat::new("120363000000000001@g.us".to_string());
        chat.is_group = true;
        chat.add_message(ChatMessage::new_incoming(
            "m1".into(),
            "a@lid".into(),
            "ping".into(),
        ));
        let mut theirs = ChatMessage::new_incoming("m2".into(), "b@lid".into(), "pong".into());
        theirs.sender_name = Some("Ana".into());
        chat.add_message(theirs);
        chat.add_message(ChatMessage::new_outgoing("m3".into(), "ok".into()));

        chat.update_participant("a@lid".into(), "Eu".into());

        assert_eq!(chat.messages[0].sender_name.as_deref(), Some("Eu"));
        assert_eq!(
            chat.messages[1].sender_name.as_deref(),
            Some("Ana"),
            "somebody else's row is not touched"
        );
        assert_eq!(
            chat.messages[2].sender_name, None,
            "your own row is named by the reader, not by the map"
        );
    }

    /// A page of history is assigned wholesale, not added a row at a time, so
    /// the per-row naming has to be run over it afterwards. Without it every
    /// reloaded reply drew the generic label where an author belonged.
    #[test]
    fn a_reloaded_reply_still_names_who_it_answers() {
        let mut chat = Chat::new("120363000000000001@g.us".to_string());
        chat.is_group = true;

        let mut original = ChatMessage::new_incoming("m1".into(), "a@lid".into(), "ping".into());
        original.sender_name = Some("Ana".into());
        let mut reply = ChatMessage::new_incoming("m2".into(), "b@lid".into(), "pong".into());
        reply.quoted = Some(crate::QuotedMessage {
            message_id: "m1".into(),
            sender: "a@lid".into(),
            sender_name: String::new(),
            preview: "ping".into(),
            kind: None,
            media: Default::default(),
            from_status: false,
            from_chat: None,
        });
        // Assigned the way hydration assigns a page.
        chat.messages = vec![original, reply];

        chat.name_quoted_authors();
        assert_eq!(chat.messages[1].quoted.as_ref().unwrap().sender_name, "Ana");
    }

    /// A reply can name a poll and leave its question out, or name nothing
    /// but the original's id. The loaded original answers for both, also when
    /// the author's name is already known.
    #[test]
    fn a_quote_that_says_nothing_takes_the_words_of_its_original() {
        let mut poll = ChatMessage::new_incoming("m1".into(), "a@lid".into(), String::new());
        poll.poll = Some(PollContent {
            question: "Which day?".into(),
            options: vec!["Saturday".into(), "Sunday".into()],
            selectable_count: 1,
            votes: Vec::new(),
        });
        for kind in [None, Some(QuotedKind::Poll)] {
            let mut reply = ChatMessage::new_incoming("m2".into(), "b@lid".into(), "Sunday".into());
            reply.quoted = Some(QuotedMessage {
                message_id: "m1".into(),
                sender: "a@lid".into(),
                sender_name: "Ana".into(),
                preview: String::new(),
                kind,
                media: Default::default(),
                from_status: false,
                from_chat: None,
            });

            let mut reloaded = Chat::new("120363000000000001@g.us".to_string());
            reloaded.is_group = true;
            let mut live = reloaded.clone();
            reloaded.messages = vec![poll.clone(), reply.clone()];
            reloaded.name_quoted_authors();
            live.add_message(poll.clone());
            live.add_message(reply);

            for chat in [reloaded, live] {
                let reply = chat.messages.iter().find(|m| m.id == "m2").unwrap();
                let quoted = reply.quoted.as_ref().unwrap();
                assert_eq!(quoted.preview, "Which day?");
                assert_eq!(quoted.kind, Some(QuotedKind::Poll));
                assert_eq!(quoted.sender_name, "Ana");
            }
        }
    }

    /// The quote bar and the bubble are the same question about the same
    /// person, so they take the same two answers: what this chat calls them,
    /// and — when nobody does — the label an unnamed author is drawn with.
    /// The bar used to know only the name stamped on the row, so a reply to
    /// somebody the participant map had named still read as a stranger.
    #[test]
    fn a_quote_names_its_author_the_way_a_bubble_does() {
        let mut chat = Chat::new("120363000000000001@g.us".to_string());
        chat.is_group = true;

        let original = ChatMessage::new_incoming("m1".into(), "a@lid".into(), "ping".into());
        let mut reply = ChatMessage::new_incoming("m2".into(), "b@lid".into(), "pong".into());
        reply.quoted = Some(crate::QuotedMessage {
            message_id: "m1".into(),
            sender: "a@lid".into(),
            sender_name: String::new(),
            preview: "ping".into(),
            kind: None,
            media: Default::default(),
            from_status: false,
            from_chat: None,
        });
        chat.messages = vec![original, reply];

        // Nobody has named them yet: both surfaces say so the same way.
        chat.name_quoted_authors();
        assert_eq!(
            chat.messages[1].quoted.as_ref().unwrap().sender_name,
            chat.messages[0].author_label(),
        );

        // The map names them, and the bar takes it — the row itself carries
        // no name, which is exactly the case the bar used to miss.
        let mut chat = Chat::new("120363000000000001@g.us".to_string());
        chat.is_group = true;
        chat.messages = vec![
            ChatMessage::new_incoming("m1".into(), "a@lid".into(), "ping".into()),
            {
                let mut reply =
                    ChatMessage::new_incoming("m2".into(), "b@lid".into(), "pong".into());
                reply.quoted = Some(crate::QuotedMessage {
                    message_id: "m1".into(),
                    sender: "a@lid".into(),
                    sender_name: String::new(),
                    preview: "ping".into(),
                    kind: None,
                    media: Default::default(),
                    from_status: false,
                    from_chat: None,
                });
                reply
            },
        ];
        chat.participants.insert("a@lid".into(), "Ana".into());

        chat.name_quoted_authors();
        assert_eq!(chat.messages[1].quoted.as_ref().unwrap().sender_name, "Ana");
    }

    #[test]
    fn chat_fallback_hides_internal_lid() {
        let lid = Chat::new("111222333444555@lid".to_string());
        let pn = Chat::new("12025550143@s.whatsapp.net".to_string());
        let legacy = Chat::new("12025550144@c.us".to_string());

        assert_eq!(lid.name, "Unknown contact");
        assert_eq!(pn.name, "+12025550143");
        assert_eq!(legacy.name, "+12025550144");
    }

    /// What one frame of a long conversation used to copy.
    ///
    /// A stopwatch rather than an assertion, so it is ignored by default. The
    /// conversation view held a `&Chat` across calls that need the app
    /// mutably, so it cloned the whole chat — every message with its text,
    /// its reaction map and its quote — on every frame, for readers that only
    /// ever look at the timeline cache.
    ///
    /// `cargo test -p velo-core --release -- --ignored conversation_clone_cost`
    #[test]
    #[ignore = "a stopwatch, not a test"]
    fn conversation_clone_cost() {
        for rows in [500usize, 1_000, 2_000, 5_000] {
            let mut chat = Chat::new("a@s.whatsapp.net".to_string());
            chat.messages = (0..rows)
                .map(|n| {
                    let mut message = ChatMessage::new_incoming(
                        format!("MSG-{n}"),
                        "a@s.whatsapp.net".to_string(),
                        "uma mensagem de tamanho bastante comum".to_string(),
                    );
                    message
                        .reactions
                        .insert("👍".to_string(), vec!["a@s.whatsapp.net".to_string()]);
                    message
                })
                .collect();

            let frames = 60u32;
            let started = wacore::time::Instant::now();
            for _ in 0..frames {
                std::hint::black_box(chat.clone());
            }
            println!(
                "{rows} messages: {:?} per frame",
                started.elapsed() / frames
            );
        }
    }
}
