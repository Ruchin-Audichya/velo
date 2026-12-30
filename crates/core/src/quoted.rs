//! The message a reply points back at.

use std::borrow::Cow;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize};

use crate::MediaContent;
use crate::cards::{no_bytes, shared_bytes};

/// The largest picture a quote carries, in bytes.
///
/// It travels inside every reply rather than through the media cache. The
/// thumbnails senders attach are a few kilobytes.
pub const MAX_QUOTE_THUMBNAIL_BYTES: usize = 32 * 1024;

/// A one-line summary of the message being replied to.
///
/// Deliberately a snapshot rather than a reference: the original may be
/// outside the loaded window, deleted, or in a chat the store has since
/// pruned, and a reply must still render its quote. [`Self::message_id`] is
/// what lets the UI jump to the original *when* it is present, and the
/// snapshot is what it falls back to when it is not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotedMessage {
    /// Id of the original, for the jump-to-original gesture.
    pub message_id: String,
    /// JID of whoever wrote it, which is what colours the quote bar — the
    /// same hue that person has everywhere else.
    pub sender: String,
    /// Display name at the time of quoting.
    pub sender_name: String,
    /// One line of the original: its text, or a poll's question. Empty for a
    /// media-only message, where [`Self::kind`] is what there is to say.
    pub preview: String,
    /// What the original was, when it was not text.
    pub kind: Option<QuotedKind>,
    /// Whether the original is a status update rather than a message of the
    /// chat this answers in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_status: bool,
    /// What else is known of an original that was not text.
    #[serde(default, skip_serializing_if = "QuotedMedia::is_empty")]
    pub media: QuotedMedia,
    /// The group the original is in, when this answers it in private.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_chat: Option<String>,
}

/// The picture and the facts of a quoted photo, video, sticker, voice note or
/// file, each only where the message that was quoted had it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotedMedia {
    /// A small JPEG, PNG or WebP. Set through [`Self::with_thumbnail`], which
    /// keeps nothing else.
    #[serde(
        default,
        skip_serializing_if = "no_bytes",
        serialize_with = "shared_bytes::serialize",
        deserialize_with = "read_thumbnail"
    )]
    pub thumbnail: Arc<Vec<u8>>,
    /// The original's size, for the shape its picture is drawn in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    /// The title of the link in a text, which says more than its address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_title: Option<String>,
}

impl QuotedMedia {
    /// What a quote of `media` says about it.
    ///
    /// Bytes too large for a quote stay out: the session reads the thumbnail
    /// the original was stored with. A view-once picture is never quoted.
    pub fn of(media: &MediaContent) -> Self {
        let facts = Self {
            thumbnail: Arc::default(),
            width: media.width,
            height: media.height,
            duration_secs: media.duration_secs,
            file_name: media.file_name.clone(),
            link_title: None,
        };
        if media.view_once {
            return facts;
        }
        facts.with_thumbnail(Some(&media.data))
    }

    /// What a quote of `message` says about the link in it, or nothing where
    /// the preview is not of an address in the text.
    pub fn of_link(preview: &crate::LinkPreview, text: &str) -> Self {
        if preview.title.is_empty() || preview.target_in(text).is_none() {
            return Self::default();
        }
        let (width, height) = preview.known_size().unzip();
        Self {
            width,
            height,
            link_title: Some(preview.title.clone()),
            ..Self::default()
        }
        .with_thumbnail(Some(&preview.thumbnail))
    }

    /// Keep `bytes` if they are a small picture, and nothing otherwise.
    #[must_use]
    pub fn with_thumbnail(mut self, bytes: Option<&[u8]>) -> Self {
        self.thumbnail = bytes
            .filter(|bytes| is_small_picture(bytes))
            .map(|bytes| Arc::new(bytes.to_vec()))
            .unwrap_or_default();
        self
    }

    /// Take from `other` what is not known here.
    pub fn fill_from(&mut self, other: Self) {
        if self.thumbnail.is_empty() {
            self.thumbnail = other.thumbnail;
        }
        // The two belong together.
        if self.width.is_none() || self.height.is_none() {
            (self.width, self.height) = (other.width, other.height);
        }
        self.duration_secs = self.duration_secs.or(other.duration_secs);
        self.file_name = self.file_name.take().or(other.file_name);
        self.link_title = self.link_title.take().or(other.link_title);
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Told by its first bytes, whatever the message called it: a peer wrote them
/// and they go to a decoder.
fn is_small_picture(bytes: &[u8]) -> bool {
    let webp = bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP");
    let known = bytes.starts_with(&[0xff, 0xd8, 0xff]) || bytes.starts_with(b"\x89PNG") || webp;
    known && bytes.len() <= MAX_QUOTE_THUMBNAIL_BYTES
}

/// A picture that is no good costs the reply its picture, not the frame.
fn read_thumbnail<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<Vec<u8>>, D::Error> {
    let bytes = shared_bytes::deserialize(from)?;
    Ok(if is_small_picture(&bytes) {
        bytes
    } else {
        Arc::default()
    })
}

/// The non-text shape of a quoted message, so the quote can say `Photo`
/// rather than nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotedKind {
    Image,
    Video,
    Audio,
    Document,
    Sticker,
    /// Its question is the quote's preview.
    Poll,
}

impl QuotedKind {
    /// Whether the original is something to look at.
    pub fn has_picture(self) -> bool {
        matches!(self, Self::Image | Self::Video | Self::Sticker)
    }

    /// The kind a quote of this message would carry.
    pub fn of_message(message: &crate::ChatMessage) -> Option<Self> {
        if message.poll.is_some() {
            return Some(Self::Poll);
        }
        message
            .media
            .as_ref()
            .and_then(|media| Self::of(&media.media_type))
    }

    /// The kind a quote of this media would carry.
    ///
    /// One mapping, so the reply drawn on this side and the quote sent to the
    /// other are describing the same thing.
    pub fn of(media_type: &crate::MediaType) -> Option<Self> {
        use crate::MediaType;
        match media_type {
            MediaType::Image => Some(Self::Image),
            MediaType::Video => Some(Self::Video),
            MediaType::Audio => Some(Self::Audio),
            MediaType::Document => Some(Self::Document),
            MediaType::Sticker => Some(Self::Sticker),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "Photo",
            Self::Video => "Video",
            Self::Audio => "Voice message",
            Self::Document => "Document",
            Self::Sticker => "Sticker",
            Self::Poll => "Poll",
        }
    }
}

impl QuotedMessage {
    /// What the original itself has to say: its text, the title of its link, a caption, a poll's
    /// question, a file's name or a voice note's length. Empty where only
    /// [`Self::kind`] is known.
    pub fn words(&self) -> Cow<'_, str> {
        let media = &self.media;
        match self.kind {
            Some(QuotedKind::Audio) => match media.duration_secs {
                Some(secs) if secs > 0 => crate::format_duration(secs).into(),
                _ => "".into(),
            },
            Some(QuotedKind::Document) => media
                .file_name
                .as_deref()
                .filter(|name| !name.trim().is_empty())
                .or_else(|| Some(&*self.preview).filter(|words| !words.trim().is_empty()))
                .unwrap_or_default()
                .into(),
            None if media.link_title.is_some() => {
                media.link_title.as_deref().unwrap_or_default().into()
            }
            _ if self.preview.trim().is_empty() => "".into(),
            _ => self.preview.as_str().into(),
        }
    }

    /// The line to draw under the sender's name.
    ///
    /// A caption wins over the media label: it is what the person actually
    /// wrote, and repeating `Photo` when there is a caption tells the reader
    /// less than the caption does.
    pub fn summary(&self) -> Cow<'_, str> {
        let words = self.words();
        if words.is_empty() {
            self.kind.map_or("Message", QuotedKind::label).into()
        } else {
            words
        }
    }

    /// Whether the envelope left out what the original said, so the original
    /// itself has to be asked. A media kind says enough on its own; a poll
    /// without its question does not.
    pub fn lacks_original(&self) -> bool {
        self.preview.trim().is_empty() && matches!(self.kind, None | Some(QuotedKind::Poll))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quoted(preview: &str, kind: Option<QuotedKind>) -> QuotedMessage {
        QuotedMessage {
            message_id: "ABC".to_string(),
            sender: "a@s.whatsapp.net".to_string(),
            sender_name: "Ana".to_string(),
            preview: preview.to_string(),
            kind,
            media: QuotedMedia::default(),
            from_status: false,
            from_chat: None,
        }
    }

    const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 1, 2, 3];

    #[test]
    fn a_voice_note_says_its_length_and_a_file_its_name() {
        let mut voice = quoted("", Some(QuotedKind::Audio));
        voice.media.duration_secs = Some(14);
        assert_eq!(voice.summary(), "0:14");
        voice.media.duration_secs = Some(0);
        assert_eq!(voice.summary(), "Voice message");

        let mut file = quoted("the new one", Some(QuotedKind::Document));
        assert_eq!(file.summary(), "the new one");
        file.media.file_name = Some("Floor plan.pdf".into());
        assert_eq!(file.summary(), "Floor plan.pdf");
        assert_eq!(quoted("", Some(QuotedKind::Document)).summary(), "Document");
        assert_eq!(quoted("", Some(QuotedKind::Poll)).summary(), "Poll");
    }

    #[test]
    fn only_a_small_picture_is_kept() {
        let kept = |bytes: &[u8]| {
            QuotedMedia::default()
                .with_thumbnail(Some(bytes))
                .thumbnail
                .len()
        };
        for picture in [JPEG, b"\x89PNG\r\n", b"RIFF\x04\0\0\0WEBPVP8 "] {
            assert_eq!(kept(picture), picture.len());
        }
        for other in [&b""[..], b"<svg/>", b"RIFF", b"GIF89a"] {
            assert_eq!(kept(other), 0);
        }
        let mut large = JPEG.to_vec();
        large.resize(MAX_QUOTE_THUMBNAIL_BYTES, 0);
        assert_eq!(kept(&large), large.len());
        large.push(0);
        assert_eq!(kept(&large), 0);
    }

    #[test]
    fn a_quote_crosses_the_wire_and_a_bad_picture_is_left_behind() {
        let mut quote = quoted("", Some(QuotedKind::Image));
        let plain = serde_json::to_value(&quote).unwrap();
        assert!(plain.get("media").is_none(), "costs nothing unused");
        assert_eq!(
            serde_json::from_value::<QuotedMessage>(plain).unwrap(),
            quote
        );

        quote.media = QuotedMedia {
            width: Some(1600),
            height: Some(1000),
            ..Default::default()
        }
        .with_thumbnail(Some(JPEG));
        let mut wire = serde_json::to_value(&quote).unwrap();
        assert_eq!(
            serde_json::from_value::<QuotedMessage>(wire.clone()).unwrap(),
            quote
        );

        let mut large = JPEG.to_vec();
        large.resize(MAX_QUOTE_THUMBNAIL_BYTES + 1, 0);
        for bad in [&large[..], b"not a picture"] {
            wire["media"]["thumbnail"] = crate::base64::encode(bad).into();
            let read: QuotedMessage = serde_json::from_value(wire.clone()).unwrap();
            assert!(read.media.thumbnail.is_empty());
            assert_eq!(read.media.width, Some(1600));
        }
    }

    #[test]
    fn a_view_once_picture_is_not_quoted() {
        let mut photo = MediaContent::image(Arc::new(JPEG.to_vec()), "image/jpeg".into(), false);
        assert_eq!(*QuotedMedia::of(&photo).thumbnail, JPEG);
        photo.view_once = true;
        assert!(QuotedMedia::of(&photo).thumbnail.is_empty());
    }

    #[test]
    fn what_is_known_is_not_replaced() {
        let mut known = QuotedMedia {
            duration_secs: Some(3),
            ..Default::default()
        };
        known.fill_from(
            QuotedMedia {
                width: Some(4),
                height: Some(5),
                duration_secs: Some(9),
                ..Default::default()
            }
            .with_thumbnail(Some(JPEG)),
        );
        assert_eq!(known.duration_secs, Some(3));
        assert_eq!((known.width, known.height), (Some(4), Some(5)));
        assert_eq!(*known.thumbnail, JPEG);
    }

    #[test]
    fn text_is_quoted_verbatim() {
        assert_eq!(
            quoted("e o áudio, tá saindo?", None).summary(),
            "e o áudio, tá saindo?"
        );
    }

    #[test]
    fn media_without_a_caption_names_its_kind() {
        assert_eq!(quoted("", Some(QuotedKind::Image)).summary(), "Photo");
        assert_eq!(
            quoted("", Some(QuotedKind::Audio)).summary(),
            "Voice message"
        );
    }

    #[test]
    fn a_caption_wins_over_the_media_label() {
        assert_eq!(
            quoted("no sítio", Some(QuotedKind::Image)).summary(),
            "no sítio"
        );
    }

    #[test]
    fn an_unknown_original_is_still_called_a_message() {
        assert_eq!(quoted("", None).summary(), "Message");
    }

    #[test]
    fn only_a_quote_that_says_nothing_asks_for_its_original() {
        assert!(quoted("", None).lacks_original());
        assert!(quoted(" ", Some(QuotedKind::Poll)).lacks_original());
        assert!(!quoted("Which day?", Some(QuotedKind::Poll)).lacks_original());
        assert!(!quoted("", Some(QuotedKind::Image)).lacks_original());
    }
}
