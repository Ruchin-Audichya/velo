//! The timeline as one frame will draw it.
//!
//! Structure only: which rows exist and in what order. Nothing here knows how
//! tall anything is, and that is the point — the rows are measured as they
//! are laid out (see `components/message_list`), so a padding changed in a
//! bubble cannot disagree with a number kept over here.
//!
//! This file used to predict every row's height so a virtual list could size
//! it in advance, which made it and `message_bubble` two halves of one
//! contract kept in step by hand. Every drift showed up as bubbles overlapping
//! or floating apart, and the wrapping guess — characters per line, with no
//! idea of the font or the width — could never have been right.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use gpui::SharedString;

use crate::components::BubbleText;
use crate::utils::crosses_day;
use velo_core::{AlbumPart, ChatMessage, TypingSummary};

/// One row of the timeline.
///
/// Date dividers and the typing indicator are list items rather than
/// decorations pinned around it: the list is virtual, so anything that takes
/// vertical space has to be something it can measure and scroll.
#[derive(Clone)]
pub enum TimelineItem {
    /// A heading over the messages of one day.
    DateDivider(DateTime<Utc>),
    /// Where the unread tail of this opening starts. Kept for as long as the
    /// chat stays open, even after the badge itself has cleared.
    UnreadDivider { count: u32 },
    Message {
        /// Index into [`MessageListCache::messages`].
        ix: usize,
        /// Whether this message starts a new run by the same author, which
        /// decides the sender name and the gap above it.
        starts_run: bool,
        /// Whether this message ends that run, which is the only bubble that
        /// keeps the authored tail.
        ends_run: bool,
        /// Every photo this row draws, itself first, when several that were
        /// sent together share it. Empty for a row that is one message.
        album: Arc<[usize]>,
    },
    /// Always last, when someone is typing.
    Typing(TypingSummary),
    /// The standing notice at the head of a conversation. Not a stored
    /// message: it describes the chat rather than something that happened in
    /// it, so it is a row rather than a fabricated history entry.
    Encryption,
}

impl TimelineItem {
    /// Whether this row draws the message at `position`.
    pub fn shows(&self, position: usize) -> bool {
        matches!(self, Self::Message { ix, album, .. }
            if *ix == position || album.contains(&position))
    }
}

/// The unread snapshot kept for the chat currently open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadMark {
    pub count: u32,
    pub first_id: Option<String>,
}

/// The timeline's rows, as one frame will draw them.
///
/// Cheap to rebuild — it walks the messages once — but rebuilt only when
/// something structural changed, because the identity of this value is what
/// tells the list whether its measurements still apply.
#[derive(Clone)]
pub struct MessageListCache {
    /// Which build of the rows this is.
    ///
    /// The virtual list caches a measured height per row index, and a row can
    /// change height without the count moving at all — an image arrives, a
    /// reaction lands, a message is revoked or a send fails and grows a retry
    /// button. Every one of those goes through the invalidation that rebuilds
    /// this, so a build number that differs from the one the list measured is
    /// exactly the signal that its measurements have stopped describing the
    /// rows.
    pub build: usize,
    pub language: crate::i18n::Language,
    /// Message count when the rows were built (invalidation check).
    pub message_count: usize,
    /// Group flag, which decides sender names and therefore run breaks.
    pub is_group: bool,
    /// The typing row that was included, so its arrival — or a change of who
    /// is typing — rebuilds the rows.
    pub typing: Option<TypingSummary>,
    /// The unread divider this opening is showing, if any.
    pub unread: Option<UnreadMark>,
    /// The rows, dividers and typing indicator included.
    pub items: Arc<[TimelineItem]>,
    /// The messages the rows index into.
    ///
    /// One `Arc` per message rather than one over the slice, because a bubble
    /// is handed its message and the list builds one per visible row per
    /// frame: from a slice that hand-off is a `ChatMessage` clone — four
    /// `String`s, a reaction map, a quote and a media handle — and from this
    /// it is a refcount. The extra allocation is paid once per rebuild, which
    /// happens when the conversation changes rather than when it is drawn.
    pub messages: Arc<[Arc<ChatMessage>]>,
    /// The element ids each message's row is drawn under.
    ///
    /// Parallel to [`Self::messages`], and here for the same reason: a bubble
    /// needs four of them, `gpui` wants each as a `SharedString`, and
    /// formatting them at the row is formatting them sixty times a second for
    /// text that has not changed since the conversation was opened.
    pub ids: Arc<[BubbleIds]>,
    /// Each message's text with its markup already resolved.
    ///
    /// Parallel to [`Self::messages`] and here for the ids' reason carried
    /// one step further. A bubble used to clone `content` into a
    /// `SharedString` and then parse it — a scan of the peer's text, a
    /// partition of its spans and two more allocations — for every visible
    /// row of every frame, for text that cannot change without this cache
    /// being rebuilt. Both are now the rebuild's cost, and a frame's is a
    /// refcount.
    pub text: Arc<[BubbleText]>,
}

/// The element ids for one message's row, formatted once.
#[derive(Clone)]
pub struct BubbleIds {
    /// The row that holds the bubble and its action bar.
    pub row: SharedString,
    /// The hover group the action bar reveals itself from. Named three times
    /// in one row, which is the whole reason this is a field.
    pub group: SharedString,
    /// The bubble itself.
    pub bubble: SharedString,
    /// Shared selection identity, built with the row cache rather than on each
    /// bubble repaint.
    pub selection_key: Arc<str>,
    /// The three controls in the action bar beside it, which is built on
    /// every frame whether or not the pointer is over the row: it is
    /// `invisible()` until a hover reveals it, not absent.
    pub react: SharedString,
    pub reply: SharedString,
    pub copy: SharedString,
    /// The optional edited indicator beside the time.
    pub edited: SharedString,
    /// The button a failed send grows.
    pub retry: SharedString,
}

impl BubbleIds {
    fn of(message: &ChatMessage) -> Self {
        let id = &message.id;
        Self {
            row: format!("row-{id}").into(),
            group: format!("bubble-{id}").into(),
            bubble: format!("msg-{id}").into(),
            selection_key: Arc::from(id.as_str()),
            react: format!("react-{id}").into(),
            reply: format!("reply-{id}").into(),
            copy: format!("copy-{id}").into(),
            edited: format!("edited-{id}").into(),
            retry: format!("retry-{id}").into(),
        }
    }
}

impl MessageListCache {
    /// How many rows at the front of these two are the same row, drawn the
    /// same way.
    ///
    /// The front is not a safe assumption on its own: the encryption notice
    /// sits at index 0 whatever else happens, and a page of older history
    /// lands *after* it — so a prepend is an insertion in the middle of the
    /// rows, not at the top of them. It can also swallow a divider, when the
    /// page's newest message shares a day with the oldest already drawn.
    pub fn common_prefix(&self, other: &Self) -> usize {
        (0..self.items.len().min(other.items.len()))
            .take_while(|ix| self.row_matches(*ix, other, *ix))
            .count()
    }

    /// The same from the end, over the rows neither side has already spent on
    /// [`Self::common_prefix`].
    pub fn common_suffix(&self, other: &Self, spent: usize) -> usize {
        let room = (self.items.len().min(other.items.len())).saturating_sub(spent);
        (1..=room)
            .take_while(|back| {
                self.row_matches(self.items.len() - back, other, other.items.len() - back)
            })
            .count()
    }

    /// Whether two rows are the same row *and* would be drawn the same way.
    ///
    /// Identity is not enough: a message that stops starting a run loses its
    /// name and avatar, which is a height the list would otherwise keep. The
    /// bytes inside a bubble are the `build` number's business; this is about
    /// what the row is.
    fn row_matches(&self, ix: usize, other: &Self, other_ix: usize) -> bool {
        match (self.items.get(ix), other.items.get(other_ix)) {
            (
                Some(TimelineItem::Message {
                    ix,
                    starts_run,
                    ends_run,
                    album,
                }),
                Some(TimelineItem::Message {
                    ix: other_ix,
                    starts_run: other_starts_run,
                    ends_run: other_ends_run,
                    album: other_album,
                }),
            ) => {
                starts_run == other_starts_run
                    && ends_run == other_ends_run
                    // The first photo is compared by id below, and the rest
                    // follow it, so how many there are is what is left.
                    && album.len() == other_album.len()
                    && self.messages.get(*ix).map(|m| &m.id)
                        == other.messages.get(*other_ix).map(|m| &m.id)
            }
            (Some(TimelineItem::DateDivider(day)), Some(TimelineItem::DateDivider(other_day))) => {
                day == other_day
            }
            (
                Some(TimelineItem::UnreadDivider { count }),
                Some(TimelineItem::UnreadDivider { count: other_count }),
            ) => count == other_count,
            (Some(TimelineItem::Typing(summary)), Some(TimelineItem::Typing(other_summary))) => {
                summary == other_summary
            }
            (Some(TimelineItem::Encryption), Some(TimelineItem::Encryption)) => true,
            _ => false,
        }
    }
}

impl MessageListCache {
    /// Build the timeline for `messages`.
    pub fn new(messages: &[ChatMessage], is_group: bool, typing: Option<TypingSummary>) -> Self {
        Self::with_unread(messages, is_group, typing, None)
    }

    /// Build the timeline, weaving in the unread divider this opening kept.
    pub fn with_unread(
        messages: &[ChatMessage],
        is_group: bool,
        typing: Option<TypingSummary>,
        unread: Option<UnreadMark>,
    ) -> Self {
        static BUILDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        Self {
            build: BUILDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            message_count: messages.len(),
            language: crate::i18n::Language::current(),
            is_group,
            items: build_items(messages, typing.clone(), unread.as_ref()).into(),
            typing,
            unread,
            ids: messages.iter().map(BubbleIds::of).collect(),
            text: messages.iter().map(BubbleText::of_message).collect(),
            messages: messages.iter().cloned().map(Arc::new).collect(),
        }
    }

    /// A local cache read changes bytes only. Keep the parsed text, row IDs
    /// and divider geometry, and invalidate just this row's measurement.
    pub(super) fn patch_media(&mut self, ix: usize, message: &ChatMessage) -> Option<usize> {
        if self.messages.get(ix)?.id != message.id {
            return None;
        }
        let row = self.items.iter().position(|item| item.shows(ix))?;
        let cached = Arc::make_mut(&mut Arc::make_mut(&mut self.messages)[ix]);
        cached.media = message.media.clone();
        Some(row)
    }

    /// Whether this snapshot still describes the current inputs.
    pub fn is_valid_for(
        &self,
        message_count: usize,
        is_group: bool,
        typing: Option<&TypingSummary>,
        unread: Option<&UnreadMark>,
    ) -> bool {
        self.language == crate::i18n::Language::current()
            && self.message_count == message_count
            && self.is_group == is_group
            && self.typing.as_ref() == typing
            && self.unread.as_ref() == unread
    }

    /// The list row of the unread divider, when this opening has one.
    pub fn unread_divider_row(&self) -> Option<usize> {
        self.items
            .iter()
            .position(|item| matches!(item, TimelineItem::UnreadDivider { .. }))
    }
}

/// The first loaded message the unread divider should sit above.
pub fn first_unread_id(messages: &[ChatMessage], mark: &UnreadMark) -> Option<String> {
    if let Some(id) = mark.first_id.as_deref()
        && messages.iter().any(|message| message.id == id)
    {
        return Some(id.to_string());
    }
    messages
        .iter()
        .find(|message| !message.is_from_me && !message.is_read)
        .map(|message| message.id.clone())
}

/// Weave dividers and the typing row into the message sequence.
fn build_items(
    messages: &[ChatMessage],
    typing: Option<TypingSummary>,
    unread: Option<&UnreadMark>,
) -> Vec<TimelineItem> {
    // One divider per day plus one row per message, plus the typing row.
    let mut items = Vec::with_capacity(messages.len() + 6);
    // Only over real history: on an empty chat the pane shows an empty state,
    // and a lone encryption notice above nothing reads as a broken screen.
    if !messages.is_empty() {
        items.push(TimelineItem::Encryption);
    }

    let unread_before = unread
        .filter(|mark| mark.count > 0)
        .and_then(|mark| first_unread_id(messages, mark));

    let albums = AlbumHeaders::in_use(messages);
    // Whether something other than a message was drawn last.
    let mut after_divider = true;

    for (ix, message) in messages.iter().enumerate() {
        let previous = ix.checked_sub(1).map(|prev| &messages[prev]);
        // The first message of the conversation always gets a divider: it
        // dates the start of what is loaded, which is the one place a reader
        // needs it most.
        let needs_divider = previous
            .map(|prev| crosses_day(&prev.timestamp, &message.timestamp))
            .unwrap_or(true);
        if needs_divider {
            items.push(TimelineItem::DateDivider(message.timestamp));
        }
        let unread_here = unread_before.as_deref() == Some(message.id.as_str());
        if unread_here && let Some(mark) = unread {
            items.push(TimelineItem::UnreadDivider { count: mark.count });
        }

        // A run is broken by a different author, a change of side, or a
        // divider — after a date heading the next message reads as a first.
        after_divider |= needs_divider || unread_here;
        let starts_run = after_divider
            || previous
                .map(|prev| prev.sender != message.sender || prev.is_from_me != message.is_from_me)
                .unwrap_or(true);

        // The message that opens an album says only that photos follow. With
        // the photos here it would be an empty bubble above them.
        if albums.hides(message) {
            after_divider |= starts_run;
            continue;
        }
        if !starts_run
            && let Some(TimelineItem::Message {
                ix: first, album, ..
            }) = items.last_mut()
            && joins_album(&messages[*first], message)
        {
            let mut photos = if album.is_empty() {
                vec![*first]
            } else {
                album.to_vec()
            };
            photos.push(ix);
            *album = photos.into();
            continue;
        }
        after_divider = false;

        items.push(TimelineItem::Message {
            ix,
            starts_run,
            ends_run: true,
            album: Arc::default(),
        });
    }

    for ix in 0..items.len() {
        if !matches!(items[ix], TimelineItem::Message { .. }) {
            continue;
        }
        let ends_run = !matches!(
            items.get(ix + 1),
            Some(TimelineItem::Message {
                starts_run: false,
                ..
            })
        );
        if let TimelineItem::Message { ends_run: slot, .. } = &mut items[ix] {
            *slot = ends_run;
        }
    }

    if let Some(summary) = typing {
        items.push(TimelineItem::Typing(summary));
    }
    items
}

/// The albums whose photos are loaded, by the id of the message opening them.
struct AlbumHeaders<'a>(std::collections::HashSet<&'a str>);

impl<'a> AlbumHeaders<'a> {
    fn in_use(messages: &'a [ChatMessage]) -> Self {
        Self(messages.iter().filter_map(album_id).collect())
    }

    fn hides(&self, message: &ChatMessage) -> bool {
        matches!(message.album, Some(AlbumPart::Header { .. }))
            && !message.revoked
            && self.0.contains(message.id.as_str())
    }
}

fn album_id(message: &ChatMessage) -> Option<&str> {
    match message.album.as_ref()? {
        AlbumPart::Item { album_id } => Some(album_id),
        AlbumPart::Header { .. } => None,
    }
}

/// Whether `message` is drawn inside the album `first` starts.
///
/// A photo with words of its own, or answering something, keeps its own bubble
/// so they are not lost, and the photos after it gather under that one. A
/// video keeps its own because it is played where it stands.
fn joins_album(first: &ChatMessage, message: &ChatMessage) -> bool {
    let photo = |message: &ChatMessage| {
        !message.revoked
            && !message.is_failed()
            && message
                .media
                .as_ref()
                .is_some_and(|media| media.media_type == velo_core::MediaType::Image)
    };
    album_id(first).is_some()
        && album_id(first) == album_id(message)
        && photo(first)
        && photo(message)
        && message.quoted.is_none()
        && message.content.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::WhatsAppApp;
    use crate::components::message_bubble::BubbleProps;
    use crate::components::{BubbleText, render_message_bubble};
    use crate::responsive::{MobilePanel, ResponsiveLayout};
    use crate::theme::ActiveProductTheme as _;
    use chrono::TimeZone;
    use gpui::{AppContext as _, ParentElement as _, Styled as _};
    use velo_core::{MessageStatus, Typist, fixtures};

    struct EditedBubbleFixture {
        app: gpui::Entity<WhatsAppApp>,
        rows: Vec<(String, bool, ChatMessage)>,
    }

    impl gpui::Render for EditedBubbleFixture {
        fn render(
            &mut self,
            window: &mut gpui::Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            let layout = ResponsiveLayout::new(
                window.viewport_size(),
                MobilePanel::Chat,
                cx.product().metrics,
            );
            gpui::div()
                .size_full()
                .flex()
                .flex_col()
                .children(self.rows.iter().cloned().map(|(jid, is_group, message)| {
                    let props = BubbleProps {
                        reaction_at: None,
                        chat_jid: jid.into(),
                        ids: BubbleIds::of(&message),
                        selection_order: 0,
                        text: BubbleText::of_message(&message),
                        message: Arc::new(message),
                        attempted_vote: None,
                        playing_message_id: None,
                        is_group,
                        is_own_number: false,
                        quoted_sender_is_self: false,
                        starts_run: true,
                        ends_run: true,
                        video_player_state: None,
                        video_frame: None,
                        decoded_image: None,
                        card_image: None,
                        album: None,
                        audio: None,
                        playback_speed: 1.0,
                        is_downloading: false,
                        is_preparing: false,
                        saved_document_path: None,
                        reaction_picker_for: None,
                        reaction_picker_full: false,
                        reaction_picker_query: String::new(),
                        reaction_picker_search: None,
                        pinned: false,
                        selecting: false,
                        selected: false,
                        reaction_names: std::collections::HashMap::new(),
                    };
                    render_message_bubble(props, self.app.clone(), layout, cx)
                }))
        }
    }

    /// That hour on that day *where the test runs*. Date dividers fall on
    /// local midnight, so a UTC fixture meant "the next day" only for
    /// machines west of UTC+1: in India, 23:00 and 08:00 UTC are the same
    /// local day, and the divider test failed there.
    fn at(day: u32, hour: u32) -> DateTime<Utc> {
        chrono::Local
            .with_ymd_and_hms(2026, 3, day, hour, 0, 0)
            .single()
            .expect("an unambiguous local time")
            .with_timezone(&Utc)
    }

    fn message(sender: &str, from_me: bool, when: DateTime<Utc>) -> ChatMessage {
        let mut msg = fixtures::message(&format!("{sender}-{}", when.timestamp()), sender, "hi");
        msg.is_from_me = from_me;
        // Dated by the calendar rather than by an offset: what these tests are
        // about is where the day dividers fall.
        msg.timestamp = when;
        msg
    }

    /// A photo of the album `album`, `offset` minutes into the day.
    fn photo(id: &str, album: &str, minute: i64) -> ChatMessage {
        let mut msg = message("a", false, at(3, 9) + chrono::Duration::minutes(minute));
        msg.id = id.into();
        msg.content.clear();
        msg.media = Some(fixtures::media(velo_core::MediaType::Image));
        msg.album = Some(AlbumPart::Item {
            album_id: album.into(),
        });
        msg
    }

    /// An album's header and `count` photos.
    fn album(count: usize) -> Vec<ChatMessage> {
        let mut header = message("a", false, at(3, 9));
        header.id = "SET".into();
        header.album = Some(AlbumPart::Header {
            expected: count as u32,
        });
        std::iter::once(header)
            .chain((0..count).map(|n| photo(&format!("P{n}"), "SET", n as i64)))
            .collect()
    }

    /// Which messages each row draws.
    fn rows(messages: &[ChatMessage]) -> Vec<Vec<usize>> {
        build_items(messages, None, None)
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Message { ix, album, .. } if album.is_empty() => Some(vec![*ix]),
                TimelineItem::Message { album, .. } => Some(album.to_vec()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn photos_sent_together_share_a_row_without_their_header() {
        for count in [2, 3, 4, 7] {
            assert_eq!(
                rows(&album(count)),
                vec![(1..=count).collect::<Vec<_>>()],
                "{count}"
            );
        }
        // One photo is a photo, and a header with none here still says so.
        assert_eq!(rows(&album(1)), vec![vec![1]]);
        assert_eq!(rows(&album(0)), vec![vec![0]]);
    }

    #[test]
    fn an_album_row_starts_the_run_its_hidden_header_would_have() {
        let items = build_items(&album(3), None, None);
        assert!(matches!(
            items.last(),
            Some(TimelineItem::Message {
                starts_run: true,
                ends_run: true,
                ..
            })
        ));
    }

    #[test]
    fn a_photo_with_something_of_its_own_to_say_leaves_the_album() {
        let mut messages = album(5);
        messages[3].content = "look at this one".into();
        assert_eq!(rows(&messages), vec![vec![1, 2], vec![3, 4, 5]]);
        messages[3].content.clear();
        messages[3].mark_revoked();
        assert_eq!(rows(&messages), vec![vec![1, 2], vec![3], vec![4, 5]]);

        let mut two = album(2);
        two.push(photo("Q0", "OTHER", 5));
        two.push(photo("Q1", "OTHER", 6));
        assert_eq!(rows(&two), vec![vec![1, 2], vec![3, 4]]);
    }

    #[test]
    fn a_photo_inside_an_album_is_found_and_patched_by_its_own_index() {
        let messages = album(4);
        let mut cache = MessageListCache::new(&messages, false, None);
        let row = cache.items.len() - 1;
        let mut filled = messages[4].clone();
        filled.media = Some(fixtures::image(vec![1, 2, 3]));
        assert_eq!(cache.patch_media(4, &filled), Some(row));
        assert_eq!(
            cache.messages[4].media.as_ref().unwrap().data.len(),
            3,
            "the photo that arrived, not the first"
        );
    }

    #[test]
    fn a_cached_timeline_is_invalid_in_another_language() {
        let mut cache = MessageListCache::new(&[], false, None);
        assert!(cache.is_valid_for(0, false, None, None));
        cache.language = match crate::i18n::Language::current() {
            crate::i18n::Language::English => crate::i18n::Language::Portuguese,
            crate::i18n::Language::Portuguese | crate::i18n::Language::Hindi => {
                crate::i18n::Language::English
            }
        };
        assert!(!cache.is_valid_for(0, false, None, None));
    }

    #[test]
    fn bubble_clones_share_the_precomputed_selection_identity() {
        let message = message("peer", false, at(13, 9));
        let ids = BubbleIds::of(&message);
        let cloned_ids = ids.clone();

        assert_eq!(ids.selection_key.as_ref(), message.id.as_str());
        assert!(Arc::ptr_eq(&ids.selection_key, &cloned_ids.selection_key));
    }

    fn kinds(items: &[TimelineItem]) -> Vec<&'static str> {
        items
            .iter()
            .map(|item| match item {
                TimelineItem::DateDivider(_) => "divider",
                TimelineItem::UnreadDivider { .. } => "unread",
                TimelineItem::Message { .. } => "message",
                TimelineItem::Typing(_) => "typing",
                TimelineItem::Encryption => "encryption",
            })
            .collect()
    }

    /// A conversation with no history can still have the other side typing,
    /// and that row is the only thing on screen with anything to say. The
    /// pane decided by the chat's messages rather than by the list's rows, so
    /// it drew "No messages yet" over a live indicator — with the list
    /// already synchronized to one row.
    #[test]
    fn a_new_chat_with_somebody_typing_has_a_row_to_draw() {
        let items = build_items(&[], Some(typing(&["Ana"])), None);
        assert_eq!(kinds(&items), vec!["typing"]);
        assert!(
            !items.is_empty(),
            "and the pane draws by this, not by the message count"
        );
    }

    /// What the timeline anchor compares: which rows the two frames have in
    /// common at either end, and therefore the stretch between them that
    /// changed. An append changes the end alone; a page of older history
    /// changes a stretch that starts *after* the encryption notice.
    #[test]
    fn what_two_frames_share_is_what_the_list_may_keep() {
        let first = message("a", false, at(13, 9));
        let last = message("a", false, at(14, 9));
        let before = MessageListCache::new(&[first.clone(), last.clone()], false, None);

        let appended = MessageListCache::new(
            &[first.clone(), last.clone(), message("a", false, at(15, 9))],
            false,
            None,
        );
        let at_ix = before.common_prefix(&appended);
        assert_eq!(
            at_ix,
            before.items.len(),
            "an append leaves every earlier row where it was"
        );
        assert_eq!(before.common_suffix(&appended, at_ix), 0);

        // A page of older history. The encryption notice is still at index 0,
        // which is exactly the row a splice at the front would trample.
        let paged = MessageListCache::new(
            &[message("a", false, at(11, 9)), first.clone(), last.clone()],
            false,
            None,
        );
        let at_ix = before.common_prefix(&paged);
        assert_eq!(at_ix, 1, "the encryption notice, and nothing after it");
        assert_eq!(
            before.common_suffix(&paged, at_ix),
            before.items.len() - 1,
            "everything else is still there, further down"
        );

        // Inserted between the two, the way a system notice stamped in the
        // past joins a conversation: neither end alone accounts for it.
        let inserted =
            MessageListCache::new(&[first, message("a", false, at(13, 18)), last], false, None);
        let at_ix = before.common_prefix(&inserted);
        assert!(at_ix > 0 && at_ix < before.items.len());
        assert!(before.common_suffix(&inserted, at_ix) < before.items.len());
    }

    /// A rebuild is the signal that something inside a row changed, and it is
    /// the only one when the count did not move.
    #[test]
    fn media_patch_preserves_other_rows_and_prior_snapshots() {
        let mut photo = ChatMessage::new_outgoing("picture".into(), "caption".into());
        let next = ChatMessage::new_outgoing("next".into(), "text".into());
        let mut cache = MessageListCache::new(&[photo.clone(), next], false, None);
        let old = cache.clone();
        photo.media = Some(velo_core::MediaContent::image(
            Arc::new(vec![1, 2, 3]),
            "image/jpeg".into(),
            false,
        ));
        assert_eq!(cache.patch_media(1, &photo), None);
        assert_eq!(cache.patch_media(0, &photo), Some(2));
        assert!(old.messages[0].media.is_none());
        assert!(cache.messages[0].media.is_some());
        assert!(Arc::ptr_eq(&old.messages[1], &cache.messages[1]));
        assert!(Arc::ptr_eq(&old.items, &cache.items));
    }

    #[test]
    #[ignore = "manual synthetic timeline cost comparison"]
    fn media_patch_cost() {
        let messages: Vec<_> = (0..10_000)
            .map(|i| {
                ChatMessage::new_outgoing(format!("m{i}"), "A message with **formatting**".into())
            })
            .collect();
        let cache = MessageListCache::new(&messages, false, None);
        let mut updated = messages[9500].clone();
        updated.media = Some(velo_core::MediaContent::image(
            Arc::new(vec![1, 2, 3]),
            "image/jpeg".into(),
            false,
        ));
        let start = wacore::time::Instant::now();
        for _ in 0..5 {
            std::hint::black_box(MessageListCache::new(&messages, false, None));
        }
        let full = start.elapsed() / 5;
        let start = wacore::time::Instant::now();
        for _ in 0..100 {
            let mut view = cache.clone();
            assert!(view.patch_media(9500, &updated).is_some());
            std::hint::black_box(view);
        }
        eprintln!(
            "10k rows, mean rebuild {full:?}, media patch {:?}",
            start.elapsed() / 100
        );
    }

    #[test]
    fn every_build_of_the_rows_is_its_own() {
        let messages = [message("a", false, at(14, 9))];
        let first = MessageListCache::new(&messages, false, None);
        let second = MessageListCache::new(&messages, false, None);
        assert_ne!(first.build, second.build);
        assert_eq!(first.message_count, second.message_count);
    }

    #[test]
    fn the_first_message_is_always_dated() {
        let items = build_items(&[message("a", false, at(14, 9))], None, None);
        assert_eq!(kinds(&items), vec!["encryption", "divider", "message"]);
    }

    #[test]
    fn a_divider_appears_only_where_the_day_changes() {
        let messages = vec![
            message("a", false, at(14, 9)),
            message("a", false, at(14, 18)),
            message("a", false, at(15, 8)),
        ];
        assert_eq!(
            kinds(&build_items(&messages, None, None)),
            vec![
                "encryption",
                "divider",
                "message",
                "message",
                "divider",
                "message"
            ]
        );
    }

    #[test]
    fn a_run_breaks_when_the_author_changes() {
        let messages = vec![
            message("a", false, at(14, 9)),
            message("a", false, at(14, 10)),
            message("b", false, at(14, 11)),
        ];
        let items = build_items(&messages, None, None);
        let runs: Vec<bool> = items
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Message { starts_run, .. } => Some(*starts_run),
                _ => None,
            })
            .collect();
        assert_eq!(runs, vec![true, false, true]);
        let ends: Vec<bool> = items
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Message { ends_run, .. } => Some(*ends_run),
                _ => None,
            })
            .collect();
        assert_eq!(ends, vec![false, true, true]);
    }

    #[test]
    fn a_run_breaks_across_a_date_divider() {
        // Otherwise the first message of a new day loses its sender name and
        // reads as a continuation of yesterday.
        let messages = vec![
            message("a", false, at(14, 23)),
            message("a", false, at(15, 8)),
        ];
        let items = build_items(&messages, None, None);
        let TimelineItem::Message { starts_run, .. } = items[4] else {
            panic!("expected a message after the second divider");
        };
        assert!(starts_run);
    }

    #[test]
    fn a_run_breaks_when_the_side_changes() {
        let messages = vec![
            message("a", false, at(14, 9)),
            message("a", true, at(14, 10)),
        ];
        let items = build_items(&messages, None, None);
        let TimelineItem::Message { starts_run, .. } = items[3] else {
            panic!("expected a second message");
        };
        assert!(starts_run, "our own reply is not a continuation of theirs");
    }

    #[test]
    fn an_unread_divider_sits_above_the_first_unread_message() {
        let mut first = message("a", false, at(14, 9));
        first.is_read = true;
        let mut unread = message("a", false, at(14, 10));
        unread.is_read = false;
        let items = build_items(
            &[first, unread.clone()],
            None,
            Some(&UnreadMark {
                count: 1,
                first_id: Some(unread.id.clone()),
            }),
        );
        assert_eq!(
            kinds(&items),
            vec!["encryption", "divider", "message", "unread", "message"]
        );
        let TimelineItem::Message { starts_run, .. } = items[4] else {
            panic!("the first unread message starts a new run");
        };
        assert!(starts_run);
    }

    #[test]
    fn typing_is_the_last_row() {
        let summary = TypingSummary {
            typists: vec![Typist {
                jid: "a@s.whatsapp.net".to_string(),
                name: "Ana".to_string(),
            }],
            total: 1,
            kind: velo_core::ComposingKind::Text,
        };
        let items = build_items(&[message("a", false, at(14, 9))], Some(summary), None);
        assert_eq!(
            kinds(&items),
            vec!["encryption", "divider", "message", "typing"]
        );
    }

    #[test]
    fn the_rows_survive_a_reason_to_rebuild() {
        let messages = vec![message("a", false, at(14, 9))];
        let cache = MessageListCache::new(&messages, false, None);
        assert!(cache.is_valid_for(1, false, None, None));
        assert!(
            !cache.is_valid_for(2, false, None, None),
            "a new message is a new row"
        );
        assert!(
            !cache.is_valid_for(1, true, None, None),
            "grouping decides sender names, so it decides run breaks"
        );
    }

    #[test]
    fn typing_arriving_rebuilds_the_rows() {
        let messages = vec![message("a", false, at(14, 9))];
        let cache = MessageListCache::new(&messages, false, None);
        assert!(!cache.is_valid_for(1, false, Some(&typing(&["Ana"])), None));
    }

    /// A second typist in a group adds an avatar to the row, so a summary
    /// that changed while staying `Some` is a different timeline.
    #[test]
    fn a_changed_typing_summary_rebuilds_the_rows() {
        let messages = vec![message("a", false, at(14, 9))];
        let cache = MessageListCache::new(&messages, true, Some(typing(&["Ana"])));
        assert!(cache.is_valid_for(1, true, Some(&typing(&["Ana"])), None));
        assert!(!cache.is_valid_for(1, true, Some(&typing(&["Ana", "Marcos"])), None));
    }

    #[gpui::test]
    fn edited_marker_renders_only_on_exact_own_and_peer_rows_in_direct_and_group_chats(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let mut rows = Vec::new();
        for (jid, prefix) in [(fixtures::PEER, "D"), (fixtures::GROUP, "G")] {
            let is_group = prefix == "G";
            let mut own = fixtures::outgoing(&format!("{prefix}-OWN"), "corrected");
            own.status = MessageStatus::Sent;
            own.edited = true;
            let mut peer = fixtures::message(
                &format!("{prefix}-PEER"),
                fixtures::PEER,
                "corrected by peer",
            );
            peer.edited = true;
            peer.sender_name = Some("Test peer".into());
            let mut revoked = fixtures::message(
                &format!("{prefix}-REVOKED"),
                fixtures::PEER,
                "[Message deleted]",
            );
            revoked.edited = true;
            revoked.revoked = true;
            rows.push((jid.into(), is_group, own));
            rows.push((jid.into(), is_group, peer));
            rows.push((
                jid.into(),
                is_group,
                fixtures::message(&format!("{prefix}-PLAIN"), fixtures::PEER, "not edited"),
            ));
            rows.push((jid.into(), is_group, revoked));
        }
        let window = cx.open_window(gpui::size(gpui::px(1000.), gpui::px(800.)), |window, cx| {
            let app = cx.new(WhatsAppApp::new);
            let fixture = cx.new(|_| EditedBubbleFixture { app, rows });
            gpui_component::Root::new(fixture, window, cx)
        });
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        for edited in [
            "edited-D-OWN",
            "edited-D-PEER",
            "edited-G-OWN",
            "edited-G-PEER",
        ] {
            assert!(cx.debug_bounds(edited).is_some(), "{edited}");
        }
        for unmarked in [
            "edited-D-PLAIN",
            "edited-D-REVOKED",
            "edited-G-PLAIN",
            "edited-G-REVOKED",
        ] {
            assert!(cx.debug_bounds(unmarked).is_none(), "{unmarked}");
        }
    }

    fn typing(names: &[&str]) -> TypingSummary {
        TypingSummary {
            typists: names
                .iter()
                .map(|n| Typist {
                    jid: format!("{n}@s.whatsapp.net"),
                    name: (*n).to_string(),
                })
                .collect(),
            total: names.len(),
            kind: velo_core::ComposingKind::Text,
        }
    }
    #[gpui::test]
    fn business_headers_footers_and_unavailable_choices_render_offline(
        cx: &mut gpui::TestAppContext,
    ) {
        use velo_core::{BusinessAction, BusinessButton, BusinessContent, BusinessKind};
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let mut message = fixtures::message("BUSINESS", fixtures::PEER, "*Your order* is ready");
        message.business = Some(BusinessContent {
            kind: BusinessKind::Template,
            header: "Order update".into(),
            body: message.content.clone(),
            footer: "_Example shop_".into(),
            buttons: vec![BusinessButton {
                label: "Track order".into(),
                action: BusinessAction::OpenLink,
            }],
            notice: None,
        });
        let rows = vec![(fixtures::PEER.into(), false, message)];
        let window = cx.open_window(gpui::size(gpui::px(1000.), gpui::px(800.)), |window, cx| {
            let app = cx.new(WhatsAppApp::new);
            let fixture = cx.new(|_| EditedBubbleFixture { app, rows });
            gpui_component::Root::new(fixture, window, cx)
        });
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        for id in [
            "business-header-BUSINESS",
            "business-footer-BUSINESS",
            "business-button-BUSINESS-0",
        ] {
            assert!(cx.debug_bounds(id).is_some(), "{id}");
        }
    }
}
