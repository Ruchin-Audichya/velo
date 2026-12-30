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
use crate::components::message_bubble::is_drawn_without_bubble;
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
        /// decides the sender name.
        starts_run: bool,
        /// Whether this message ends that run, which in a group is where the
        /// sender's picture goes.
        ends_run: bool,
        /// Every photo or file this row draws, itself first, when several that
        /// were sent together share it. Empty for a row that is one message.
        album: Arc<[usize]>,
        /// Whether its bubble meets the one above it or below it in the run.
        /// A sticker or an emoji without a bubble is in the run and meets
        /// nothing, so the bubbles around it are rounded off.
        meets_above: bool,
        meets_below: bool,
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
    /// The controls beside it. On a phone they are a bar with all three, built
    /// on every frame whether or not the pointer is over the row: it is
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
    pub(super) fn of(message: &ChatMessage) -> Self {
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
                    meets_above,
                    meets_below,
                }),
                Some(TimelineItem::Message {
                    ix: other_ix,
                    starts_run: other_starts_run,
                    ends_run: other_ends_run,
                    album: other_album,
                    meets_above: other_meets_above,
                    meets_below: other_meets_below,
                }),
            ) => {
                starts_run == other_starts_run
                    && ends_run == other_ends_run
                    // The first photo is compared by id below, and the rest
                    // follow it, so how many there are is what is left.
                    && album.len() == other_album.len()
                    && meets_above == other_meets_above
                    && meets_below == other_meets_below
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
            items: build_items(messages, is_group, typing.clone(), unread.as_ref()).into(),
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

    /// Which line of its block of files the message at `position` is on.
    pub fn file_line(&self, row: usize, position: usize) -> usize {
        let is_page = self
            .messages
            .get(position)
            .and_then(|message| message.media.as_ref())
            .is_some_and(crate::components::message_bubble::files::is_page);
        match self.items.get(row) {
            Some(TimelineItem::Message { album, .. }) if is_page => {
                album.iter().position(|ix| *ix == position).unwrap_or(0) / 2
            }
            _ => 0,
        }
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
    is_group: bool,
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
    let mut previous_bare = false;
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

        // A run is broken by a different author, a change of side, a divider
        // — after a date heading the next message reads as a first — or a row
        // nobody typed, which is drawn between the two sides whoever it names.
        after_divider |= needs_divider || unread_here;
        let starts_run = after_divider
            || message.system.is_some()
            || previous.is_none_or(|prev| prev.system.is_some() || !prev.same_author(message));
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
            && (joins_album(&messages[*first], message)
                || joins_files(&messages[*first], album.len(), previous, message))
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
        let bare = is_drawn_without_bubble(message);
        let meets_above = !starts_run && !bare && !previous_bare;
        previous_bare = bare;

        items.push(TimelineItem::Message {
            ix,
            starts_run,
            ends_run: true,
            album: Arc::default(),
            meets_above,
            meets_below: false,
        });
    }

    for ix in 0..items.len() {
        if !matches!(items[ix], TimelineItem::Message { .. }) {
            continue;
        }
        let (ends, meets) = match items.get(ix + 1) {
            Some(TimelineItem::Message {
                starts_run,
                meets_above,
                ..
            }) => (*starts_run, *meets_above),
            _ => (true, false),
        };
        if let TimelineItem::Message {
            ends_run,
            meets_below,
            ..
        } = &mut items[ix]
        {
            *ends_run = ends;
            *meets_below = meets;
        }
    }

    if let Some(summary) = typing {
        // What one person is writing goes on with the run of their last
        // message, as the message it becomes will.
        if let Some(TimelineItem::Message {
            ix,
            ends_run,
            meets_below,
            ..
        }) = items.last_mut()
            && goes_on(
                &messages[*ix],
                is_group,
                &summary,
                velo_core::clock::now_utc(),
            )
        {
            *ends_run = false;
            *meets_below = !is_drawn_without_bubble(&messages[*ix]);
        }
        items.push(TimelineItem::Typing(summary));
    }
    items
}

/// Whether what is being written `now` will follow `last` in one run: it is
/// from the same person, with no new day between them.
fn goes_on(
    last: &ChatMessage,
    is_group: bool,
    typing: &TypingSummary,
    now: chrono::DateTime<chrono::Utc>,
) -> bool {
    if last.is_from_me || last.system.is_some() || crosses_day(&last.timestamp, &now) {
        return false;
    }
    match typing.typists.as_slice() {
        [typist] if typing.total == 1 => !is_group || last.is_written_by(&typist.jid),
        _ => false,
    }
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

/// How many files one block holds. A row is laid out as a whole, so a chat of
/// nothing but files must not become a single row.
const FILES_IN_A_BLOCK: usize = 10;

/// How far apart two files may arrive and still be read as sent together.
const FILES_TOGETHER: chrono::TimeDelta = chrono::TimeDelta::minutes(5);

/// Whether `message` is drawn in the block of files `first` starts, which holds
/// `held` messages already (none is a block of one) and ends in `previous`.
///
/// WhatsApp has no album for files, so what makes a block is one person
/// sending them close together with nothing in between.
fn joins_files(
    first: &ChatMessage,
    held: usize,
    previous: Option<&ChatMessage>,
    message: &ChatMessage,
) -> bool {
    held < FILES_IN_A_BLOCK
        && is_plain_file(first)
        && is_plain_file(message)
        && first.forwarded == message.forwarded
        && previous.is_some_and(|previous| {
            (message.timestamp - previous.timestamp).abs() <= FILES_TOGETHER
        })
}

/// A file with nothing of its own to say beside it.
fn is_plain_file(message: &ChatMessage) -> bool {
    !message.revoked
        && !message.is_failed()
        && message.quoted.is_none()
        && message.business.is_none()
        && message.system.is_none()
        && message.content.is_empty()
        && message
            .media
            .as_ref()
            .is_some_and(crate::components::message_bubble::files::is_page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::WhatsAppApp;
    use crate::components::message_bubble::BubbleProps;
    use crate::components::{BubbleText, render_message_bubble};
    use crate::responsive::{MobilePanel, ResponsiveLayout};
    use crate::retained_image::RetainedImage;
    use crate::theme::ActiveProductTheme as _;
    use chrono::TimeZone;
    use gpui::{AppContext as _, ParentElement as _, Styled as _};
    use velo_core::{MessageStatus, Typist, fixtures};

    struct EditedBubbleFixture {
        app: gpui::Entity<WhatsAppApp>,
        rows: Vec<(String, bool, ChatMessage)>,
        /// Drawn as every row's photo or poster.
        picture: Option<RetainedImage>,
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
                    let reaction_faces = self.app.read(cx).reaction_faces(&jid, &message);
                    let props = BubbleProps {
                        reaction_at: None,
                        sender_device: velo_core::SenderDevice::of(&message),
                        chat_jid: jid.into(),
                        ids: BubbleIds::of(&message),
                        selection_order: 0,
                        text: BubbleText::of_message(&message),
                        message: Arc::new(message),
                        poll_marks: Default::default(),
                        announcements: false,
                        playing_message_id: None,
                        is_group,
                        is_own_number: false,
                        quoted_sender_is_self: false,
                        quoted_group: None,
                        starts_run: true,
                        picture_place: None,
                        in_sight: Default::default(),
                        voice_sender: None,
                        meets_above: false,
                        meets_below: false,
                        video_poster: None,
                        decoded_image: self.picture.clone(),
                        card_image: None,
                        link_picture: None,
                        album: None,
                        files: Vec::new(),
                        audio: None,
                        playback_speed: 1.0,
                        transcript: None,
                        is_downloading: false,
                        is_preparing: false,
                        saved_document_path: None,
                        reaction_picker_for: None,
                        reaction_picker_full: false,
                        reaction_picker_query: String::new(),
                        reaction_picker_search: None,
                        reaction_picker_stickers: None,
                        posting_blocked: None,
                        pinned: false,
                        selecting: false,
                        selected: false,
                        reaction_faces,
                        reaction_stickers: Default::default(),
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

    /// A file with nothing beside it, `minute` minutes into the day.
    fn file(id: &str, minute: i64) -> ChatMessage {
        let mut msg = message("a", false, at(3, 9) + chrono::Duration::minutes(minute));
        msg.id = id.into();
        msg.content.clear();
        msg.media = Some(velo_core::MediaContent::document(
            "application/pdf".into(),
            Some(format!("{id}.pdf")),
        ));
        msg
    }

    fn files(count: usize) -> Vec<ChatMessage> {
        (0..count)
            .map(|n| file(&format!("F{n}"), n as i64))
            .collect()
    }

    #[test]
    fn files_sent_close_together_share_a_row() {
        for count in [2, 3, 4, 7] {
            assert_eq!(rows(&files(count)), vec![(0..count).collect::<Vec<_>>()]);
        }
        assert_eq!(rows(&files(1)), vec![vec![0]]);
        // A row is laid out whole, so there is an end to a block.
        let long = rows(&files(FILES_IN_A_BLOCK + 3));
        assert_eq!(long.len(), 2);
        assert_eq!(long[0].len(), FILES_IN_A_BLOCK);
        assert_eq!(long[1].len(), 3);
    }

    #[test]
    fn a_file_with_something_of_its_own_to_say_stands_alone() {
        type Change = fn(&mut ChatMessage);
        let changes: [Change; 6] = [
            |m| m.content = "the last one".into(),
            |m| {
                m.quoted = Some(velo_core::QuotedMessage {
                    message_id: "Q".into(),
                    sender: "a".into(),
                    sender_name: "a".into(),
                    preview: "which?".into(),
                    kind: None,
                    from_status: false,
                    from_chat: None,
                })
            },
            |m| m.revoked = true,
            |m| m.is_from_me = true,
            |m| m.timestamp += FILES_TOGETHER * 2,
            |m| {
                m.media = Some(velo_core::MediaContent::document(
                    "audio/mpeg".into(),
                    Some("song.mp3".into()),
                ))
            },
        ];
        for (n, change) in changes.into_iter().enumerate() {
            let mut messages = files(3);
            messages.truncate(2);
            change(&mut messages[1]);
            assert_eq!(rows(&messages), vec![vec![0], vec![1]], "{n}");
        }
        // Someone else's words end a block, and the next files begin another.
        let mut messages = files(5);
        messages[2] = message("b", false, messages[2].timestamp);
        assert_eq!(rows(&messages), vec![vec![0, 1], vec![2], vec![3, 4]]);
        // A photo is no file.
        let mut mixed = files(2);
        mixed[1] = photo("P", "SET", 1);
        assert_eq!(rows(&mixed), vec![vec![0], vec![1]]);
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
        build_items(messages, true, None, None)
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
        let items = build_items(&album(3), true, None, None);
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
            _ => crate::i18n::Language::English,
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
        let items = build_items(&[], true, Some(typing(&["Ana"])), None);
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
        let items = build_items(&[message("a", false, at(14, 9))], true, None, None);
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
            kinds(&build_items(&messages, true, None, None)),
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
        let items = build_items(&messages, true, None, None);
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
        let items = build_items(&messages, true, None, None);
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
        let items = build_items(&messages, true, None, None);
        let TimelineItem::Message { starts_run, .. } = items[3] else {
            panic!("expected a second message");
        };
        assert!(starts_run, "our own reply is not a continuation of theirs");
    }

    /// `(starts_run, ends_run)` of every message row.
    fn runs(messages: &[ChatMessage]) -> Vec<(bool, bool)> {
        build_items(messages, true, None, None)
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Message {
                    starts_run,
                    ends_run,
                    ..
                } => Some((*starts_run, *ends_run)),
                _ => None,
            })
            .collect()
    }

    /// What we just sent is still by `"Me"`, and what the store gave back is
    /// by this account's address. Both are ours.
    #[test]
    fn a_run_survives_one_person_under_several_addresses() {
        let whole = vec![(true, false), (false, false), (false, true)];
        assert_eq!(
            runs(&[
                message("sample0:3@example.invalid", true, at(14, 9)),
                message("Me", true, at(14, 10)),
                message("sample0@example.invalid", true, at(14, 11)),
            ]),
            whole
        );
        assert_eq!(
            runs(&[
                message("sample1@example.invalid", false, at(14, 9)),
                message("sample1:7@example.invalid", false, at(14, 10)),
                message("sample1@example.invalid", false, at(14, 11)),
            ]),
            whole
        );
    }

    /// A call is stored under whoever placed it, so the author alone carried
    /// the run across the row and the next message lost its sender name.
    #[test]
    fn a_run_breaks_around_a_row_nobody_typed() {
        let mut call = message("a", false, at(14, 10));
        call.system = Some(velo_core::SystemNotice::GroupChanged("Renamed".into()));
        assert_eq!(
            runs(&[
                message("a", false, at(14, 9)),
                call,
                message("a", false, at(14, 11)),
            ]),
            vec![(true, true); 3]
        );
    }

    /// An emoji without a bubble stays in its author's run, so the name and
    /// the picture are not repeated around it, but no bubble meets it.
    #[test]
    fn bubbles_do_not_meet_an_emoji_without_one() {
        let said = |text: &str, hour| {
            let mut said = message("a", false, at(14, hour));
            said.content = text.into();
            said
        };
        let items = build_items(
            &[
                said("One", 9),
                said("Two", 10),
                said("😂", 11),
                said("Three", 12),
                said("Four", 13),
            ],
            true,
            None,
            None,
        );
        let rows: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Message {
                    starts_run,
                    ends_run,
                    meets_above,
                    meets_below,
                    ..
                } => Some((*starts_run, *ends_run, *meets_above, *meets_below)),
                _ => None,
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                (true, false, false, true),
                (false, false, true, false),
                (false, false, false, false),
                (false, false, false, true),
                (false, true, true, false),
            ]
        );
    }

    #[gpui::test]
    fn emoji_alone_are_large_and_have_no_bubble(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let said = |id: &str, text: &str| {
            (
                fixtures::PEER.to_owned(),
                true,
                fixtures::message(id, fixtures::PEER, text),
            )
        };
        let mut reply = said("REPLY", "😂");
        reply.2.quoted = Some(velo_core::QuotedMessage {
            message_id: "Q".into(),
            sender: fixtures::PEER.into(),
            sender_name: "Mira".into(),
            preview: "Lunch?".into(),
            kind: None,
            from_status: false,
            from_chat: None,
        });
        let mut sticker = said("STICKER", "");
        sticker.2.media = Some(velo_core::MediaContent::sticker(
            Arc::default(),
            "image/webp".into(),
            false,
            false,
        ));
        let mut rows = vec![
            said("ONE", "😂"),
            said("THREE", "😂👍🏽❤"),
            said("FOUR", "😂😂😂😂"),
            reply,
            sticker,
        ];
        for (_, _, message) in &mut rows {
            message
                .reactions
                .insert("👍".into(), vec![fixtures::PEER.into()]);
        }
        let window = cx.open_window(gpui::size(gpui::px(700.), gpui::px(1200.)), |window, cx| {
            let app = cx.new(WhatsAppApp::new);
            let fixture = cx.new(|_| EditedBubbleFixture {
                app,
                rows,
                picture: None,
            });
            gpui_component::Root::new(fixture, window, cx)
        });
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let metrics = cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            cx.product().metrics
        });

        let one = cx.debug_bounds("message-text-wrap-ONE").unwrap().size;
        let near = |a: gpui::Pixels, b: gpui::Pixels| (a - b).abs() < gpui::px(1.);
        assert!(near(one.width, metrics.emoji_alone(1)), "{one:?}");
        assert!(near(one.height, metrics.emoji_alone(1)), "{one:?}");
        let three = cx.debug_bounds("message-text-wrap-THREE").unwrap().size;
        assert!(near(three.height, metrics.emoji_alone(3)), "{three:?}");
        assert!(three.width > three.height * 3.);
        // The time and the sender's name have a pill each.
        assert!(cx.debug_bounds("sticker-meta-ONE").is_some());
        assert!(cx.debug_bounds("sticker-header-ONE").is_some());
        assert!(cx.debug_bounds("sticker-meta-FOUR").is_none());
        assert!(cx.debug_bounds("sticker-meta-REPLY").is_none());
        let reply = cx.debug_bounds("message-text-wrap-REPLY").unwrap().size;
        assert!(reply.height < metrics.emoji_alone(1));

        // Reactions leave the time readable, and still overlap a bubble.
        for (chip, pill) in [
            ("reaction-chip-ONE-0", "sticker-meta-ONE"),
            ("reaction-chip-STICKER-0", "sticker-meta-STICKER"),
        ] {
            let chip = cx.debug_bounds(chip).unwrap();
            let pill = cx.debug_bounds(pill).unwrap();
            assert!(chip.top() >= pill.bottom(), "{chip:?} {pill:?}");
        }
        let chip = cx.debug_bounds("reaction-chip-FOUR-0").unwrap();
        let bubble = cx.debug_bounds("msg-FOUR").unwrap();
        assert!(chip.top() < bubble.bottom(), "{chip:?} {bubble:?}");
    }

    #[test]
    fn an_unread_divider_sits_above_the_first_unread_message() {
        let mut first = message("a", false, at(14, 9));
        first.is_read = true;
        let mut unread = message("a", false, at(14, 10));
        unread.is_read = false;
        let items = build_items(
            &[first, unread.clone()],
            true,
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
        let items = build_items(&[message("a", false, at(14, 9))], true, Some(summary), None);
        assert_eq!(
            kinds(&items),
            vec!["encryption", "divider", "message", "typing"]
        );
    }

    #[test]
    fn typing_goes_on_with_a_run_of_the_same_person() {
        let goes = |sender: &str, from_me: bool, group: bool, names: &[&str]| {
            let mut last = message("a", from_me, at(14, 9));
            last.sender = sender.into();
            goes_on(&last, group, &typing(names), at(14, 9))
        };
        assert!(goes("Ana:3@s.whatsapp.net", false, true, &["Ana"]));
        assert!(!goes("Ben@s.whatsapp.net", false, true, &["Ana"]));
        assert!(!goes("Ana@s.whatsapp.net", false, true, &["Ana", "Ben"]));
        assert!(!goes("Me", true, false, &["Ana"]));
        // Only one person can be writing there, whatever their address.
        assert!(goes("123@lid", false, false, &["Ana"]));
        // What they write today comes after a new heading.
        let last = message("a", false, at(14, 9));
        assert!(!goes_on(&last, false, &typing(&["Ana"]), at(16, 9)));

        // The bubble above is drawn as one with more below it.
        for (sent, joined) in [(velo_core::clock::now_utc(), true), (at(14, 9), false)] {
            let last = message("a", false, sent);
            let items = build_items(&[last], false, Some(typing(&["Ana"])), None);
            let TimelineItem::Message {
                ends_run,
                meets_below,
                ..
            } = items[items.len() - 2]
            else {
                panic!("the message is above the typing row");
            };
            assert_eq!((ends_run, meets_below), (!joined, joined));
        }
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
            let fixture = cx.new(|_| EditedBubbleFixture {
                app,
                rows,
                picture: None,
            });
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

    #[gpui::test]
    fn many_reactions_wrap_inside_a_narrow_conversation(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let emoji = [
            "👍", "😂", "😮", "😢", "🙏", "🎉", "🔥", "👏", "💯", "😍", "🤔", "😅", "🥳", "😎",
            "🤝", "💪", "🌟", "🍀", "🎈", "📷",
        ];
        let mut message = fixtures::message("REACTED", fixtures::PEER, "hi");
        for (which, emoji) in emoji.iter().enumerate() {
            let people = if which == 0 { 7 } else { 2 };
            message.reactions.insert(
                (*emoji).into(),
                (0..people)
                    .map(|n| format!("{which}{n}@s.whatsapp.net"))
                    .collect(),
            );
        }
        let rows = vec![(fixtures::PEER.into(), true, message)];
        let window = cx.open_window(gpui::size(gpui::px(480.), gpui::px(800.)), |window, cx| {
            let app = cx.new(WhatsAppApp::new);
            let fixture = cx.new(|_| EditedBubbleFixture {
                app,
                rows,
                picture: None,
            });
            gpui_component::Root::new(fixture, window, cx)
        });
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let first = cx.debug_bounds("reaction-chip-REACTED-0").unwrap();
        let last = cx.debug_bounds("reaction-chip-REACTED-19").unwrap();
        assert!(last.top() >= first.bottom(), "{first:?} {last:?}");
        for chip in [first, last] {
            assert!(chip.left() >= gpui::px(0.) && chip.right() <= gpui::px(480.));
        }
        assert_eq!(first.size.height, last.size.height);
    }

    #[gpui::test]
    fn a_known_device_is_marked_and_an_unknown_one_is_not(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let ids = [
            "AC00112233445566778899AABBCCDDEE",
            "3A00112233445566778A",
            "3EB000112233445566AABB",
            "UNKNOWN",
        ];
        let rows = ids
            .into_iter()
            .map(|id| {
                let message = fixtures::message(id, fixtures::PEER, "ok");
                (fixtures::PEER.into(), false, message)
            })
            .collect();
        let window = cx.open_window(gpui::size(gpui::px(1000.), gpui::px(800.)), |window, cx| {
            let app = cx.new(WhatsAppApp::new);
            let fixture = cx.new(|_| EditedBubbleFixture {
                app,
                rows,
                picture: None,
            });
            gpui_component::Root::new(fixture, window, cx)
        });
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        for known in [
            "device-AC00112233445566778899AABBCCDDEE",
            "device-3A00112233445566778A",
            "device-3EB000112233445566AABB",
        ] {
            assert!(cx.debug_bounds(known).is_some(), "{known}");
        }
        assert!(cx.debug_bounds("device-UNKNOWN").is_none());
    }

    #[gpui::test]
    fn a_picture_has_the_same_edge_in_every_bubble(cx: &mut gpui::TestAppContext) {
        use velo_core::{BusinessContent, BusinessKind, MediaContent, QuotedMessage};
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        // One real file for all, so its own shape differs from most boxes.
        let mut file = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(16, 10)
            .write_to(&mut file, image::ImageFormat::Png)
            .unwrap();
        let file = Arc::new(file.into_inner());
        let picture = RetainedImage::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            file.to_vec(),
        ));
        let photo = |width, height| {
            MediaContent::image(file.clone(), "image/png".into(), false)
                .with_size(Some(width), Some(height))
        };
        let received = |id: &str, caption: &str, media: MediaContent| {
            let mut message = fixtures::message(id, fixtures::PEER, caption);
            message.media = Some(media);
            message
        };
        let sent = |id: &str, caption: &str, media: MediaContent| {
            let mut message = fixtures::outgoing(id, caption);
            message.media = Some(media);
            message
        };
        let long = "The west wall, before the lights went up and the last two frames were moved";
        let mut quoting = sent("QUOTE", "", photo(1600, 1000));
        quoting.quoted = Some(QuotedMessage {
            message_id: "EARLIER".into(),
            sender: fixtures::PEER.into(),
            sender_name: "Mira".into(),
            preview: long.into(),
            kind: None,
            from_status: false,
            from_chat: None,
        });
        let mut card = received("CARD", "It is at the front desk.", photo(1600, 1000));
        card.business = Some(BusinessContent {
            kind: BusinessKind::Template,
            header: "Your order is ready".into(),
            body: card.content.clone(),
            footer: String::new(),
            buttons: Vec::new(),
            notice: None,
        });
        let video = MediaContent::video(file.clone(), Some(75)).with_size(Some(4000), Some(200));
        // The message, whether it is in a group, and whether words are over
        // and under its picture.
        let cases = [
            (sent("SENT", "", photo(1600, 1000)), false, false, false),
            (received("GOT", "", photo(1600, 1000)), false, false, false),
            (received("NAMED", "", photo(1600, 1000)), true, true, false),
            (quoting, false, true, false),
            (sent("SHORT", "Ok", photo(1600, 1000)), false, false, true),
            (received("LONG", long, photo(900, 1600)), true, true, true),
            (sent("TINY", "", photo(12, 12)), false, false, false),
            (sent("FLAT", "", photo(4000, 200)), false, false, false),
            (received("VIDEO", "", video), false, false, false),
            (card, false, true, true),
        ];
        let rows = cases
            .iter()
            .map(|(message, is_group, ..)| (fixtures::PEER.into(), *is_group, message.clone()))
            .collect();
        let shown = picture.clone();
        let window = cx.open_window(
            gpui::size(gpui::px(1400.), gpui::px(5000.)),
            |window, cx| {
                let app = cx.new(WhatsAppApp::new);
                let fixture = cx.new(|_| EditedBubbleFixture {
                    app,
                    rows,
                    picture: Some(shown),
                });
                gpui_component::Root::new(fixture, window, cx)
            },
        );
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        // Once to ask for the file and again to lay out what was decoded.
        for _ in 0..2 {
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        }
        assert!(cx.update(|_, cx| picture.decoded(false, cx)).is_some());
        let metrics = cx.update(|_, cx| cx.product().metrics);
        let inset = metrics.media_inset();
        for (message, _, over, under) in cases {
            let id = message.id;
            let mut bounds = |part: &str| cx.debug_bounds(format!("{part}-{id}").leak());
            let bubble = bounds("msg").expect("bubble");
            let picture = bounds("picture").expect("picture");
            let near = |what: &str, a: gpui::Pixels, b: gpui::Pixels| {
                assert!(
                    (a - b).abs() < gpui::px(0.6),
                    "{id}: {what}, {a:?} and {b:?}"
                );
            };
            let image = bounds("picture-image").expect("decoded picture");
            near("image, left", image.left(), picture.left());
            near("image, right", image.right(), picture.right());
            near("image, top", image.top(), picture.top());
            near("image, bottom", image.bottom(), picture.bottom());
            // A theme with bordered bubbles adds its hairline to the inset.
            let edge = picture.left() - bubble.left();
            assert!(
                edge >= inset - gpui::px(0.6) && edge <= inset + gpui::px(1.6),
                "{id}: {edge:?}"
            );
            near("right edge", bubble.right() - picture.right(), edge);
            if over {
                assert!(picture.top() - bubble.top() > metrics.bubble_padding_y());
            } else {
                near("top edge", picture.top() - bubble.top(), edge);
            }
            let time = bounds("picture-time");
            if under {
                assert!(time.is_none(), "{id}: the time belongs beside the words");
                let text = bounds("message-text-wrap").expect("caption");
                assert!(text.top() > picture.bottom(), "{id}");
                assert!(text.right() < bubble.right(), "{id}");
            } else {
                near("bottom edge", bubble.bottom() - picture.bottom(), edge);
                let time = time.expect("the time over the picture");
                let gap = metrics.space_sm();
                near("time, right", picture.right() - time.right(), gap);
                near("time, bottom", picture.bottom() - time.bottom(), gap);
                assert!(time.left() >= picture.left(), "{id}");
            }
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
    /// The time and the ticks of a voice note are where a text has them: as
    /// far from the bubble's right side and from its bottom.
    #[gpui::test]
    fn a_voice_note_has_its_time_in_the_corner_of_a_text(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let note = |mut message: ChatMessage, secs| {
            message.content.clear();
            message.media = Some(
                velo_core::MediaContent::audio(
                    Arc::new(vec![0; 4]),
                    "audio/ogg".into(),
                    Some(secs),
                    None,
                )
                .with_voice_note(true),
            );
            message
        };
        let own = |id: &str| {
            let mut message = fixtures::outgoing(id, "See you at four");
            message.status = MessageStatus::Read;
            message
        };
        let peer = |id: &str| fixtures::message(id, fixtures::PEER, "See you at four");
        let rows = [
            own("TEXT-OWN"),
            note(own("NOTE-OWN"), 3),
            note(own("LONG-OWN"), 90),
            peer("TEXT-PEER"),
            note(peer("NOTE-PEER"), 3),
            note(peer("LONG-PEER"), 90),
        ]
        .map(|message| (fixtures::PEER.to_owned(), false, message))
        .to_vec();
        let window = cx.open_window(gpui::size(gpui::px(1000.), gpui::px(800.)), |window, cx| {
            let app = cx.new(WhatsAppApp::new);
            let fixture = cx.new(|_| EditedBubbleFixture {
                app,
                rows,
                picture: None,
            });
            gpui_component::Root::new(fixture, window, cx)
        });
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let mut corner = |bubble, meta| {
            let bubble = cx.debug_bounds(bubble).expect(bubble);
            let meta = cx.debug_bounds(meta).expect(meta);
            (
                f32::from(bubble.right() - meta.right()),
                f32::from(bubble.bottom() - meta.bottom()),
            )
        };
        for (text, notes) in [
            (
                corner("msg-TEXT-OWN", "meta-TEXT-OWN"),
                [
                    corner("msg-NOTE-OWN", "meta-NOTE-OWN"),
                    corner("msg-LONG-OWN", "meta-LONG-OWN"),
                ],
            ),
            (
                corner("msg-TEXT-PEER", "meta-TEXT-PEER"),
                [
                    corner("msg-NOTE-PEER", "meta-NOTE-PEER"),
                    corner("msg-LONG-PEER", "meta-LONG-PEER"),
                ],
            ),
        ] {
            for note in notes {
                assert!((text.0 - note.0).abs() < 0.6, "right: {text:?} {note:?}");
                assert!((text.1 - note.1).abs() < 0.6, "bottom: {text:?} {note:?}");
            }
        }
        assert!(cx.debug_bounds("voice-mic-NOTE-OWN").is_some());
        assert!(cx.debug_bounds("voice-mic-NOTE-PEER").is_some());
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
            let fixture = cx.new(|_| EditedBubbleFixture {
                app,
                rows,
                picture: None,
            });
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
