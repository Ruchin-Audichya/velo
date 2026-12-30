//! What a location, a link preview and a photo album say beyond their text.
//!
//! Display facts only, read off the message that carried them. The page behind
//! a received link is never asked: a preview shows what its sender attached,
//! and a larger picture comes from WhatsApp's media servers like any photo.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::DownloadableMedia;

/// The largest inline picture a card keeps.
///
/// It travels inside the message rather than through the media cache, so it is
/// bounded where a photo is not. Senders attach a few kilobytes.
pub const MAX_CARD_THUMBNAIL_BYTES: usize = 48 * 1024;

/// The longest title, description or address a card keeps, in bytes.
const MAX_CARD_TEXT_BYTES: usize = 1024;

/// A place somebody shared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocationContent {
    /// Millionths of a degree, about ten centimetres. Whole numbers because a
    /// message is compared for equality and a float cannot be.
    pub latitude_e6: i32,
    pub longitude_e6: i32,
    /// Whether the sender is sharing where they are as they move. The message
    /// holds one point, and does not say when the sharing ends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
    #[serde(default, skip_serializing_if = "no_bytes", with = "shared_bytes")]
    pub thumbnail: Arc<Vec<u8>>,
}

impl LocationContent {
    /// `None` for coordinates that are not on the globe, so a malformed
    /// message never becomes a link to a place nobody named.
    pub fn new(latitude: f64, longitude: f64) -> Option<Self> {
        let on_globe = latitude.is_finite()
            && longitude.is_finite()
            && latitude.abs() <= 90.
            && longitude.abs() <= 180.;
        on_globe.then(|| Self {
            latitude_e6: (latitude * 1e6).round() as i32,
            longitude_e6: (longitude * 1e6).round() as i32,
            live: false,
            thumbnail: Arc::default(),
        })
    }

    #[must_use]
    pub fn with_thumbnail(mut self, jpeg: Option<&[u8]>) -> Self {
        self.thumbnail = card_thumbnail(jpeg);
        self
    }

    /// "52.520008, 13.404954".
    pub fn coordinates(&self) -> String {
        format!(
            "{}, {}",
            degrees(self.latitude_e6),
            degrees(self.longitude_e6)
        )
    }

    /// Where the point opens in a browser.
    pub fn map_url(&self) -> String {
        let (lat, lon) = (degrees(self.latitude_e6), degrees(self.longitude_e6));
        format!("https://www.openstreetmap.org/?mlat={lat}&mlon={lon}#map=16/{lat}/{lon}")
    }
}

fn degrees(e6: i32) -> String {
    let sign = if e6 < 0 { "-" } else { "" };
    let whole = e6.unsigned_abs();
    format!("{sign}{}.{:06}", whole / 1_000_000, whole % 1_000_000)
}

/// What a link in a message leads to, as its sender's client described it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkPreview {
    /// The address as it stands in the message's text.
    pub url: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "no_bytes", with = "shared_bytes")]
    pub thumbnail: Arc<Vec<u8>>,
    /// The larger picture, which WhatsApp's media servers hold. `None` once it
    /// is known to be gone from them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Box<DownloadableMedia>>,
    /// Its width and height as the sender gave them, so that its place can be
    /// kept free before it is here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_size: Option<(u32, u32)>,
    /// The sender's client says that the link plays a video.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub video: bool,
}

impl LinkPreview {
    /// A preview of `url`, or `None` where there is nothing to say about it.
    pub fn new(url: &str, title: &str, description: &str) -> Option<Self> {
        let title = one_line(title);
        let description = one_line(description);
        if url.is_empty() || (title.is_empty() && description.is_empty()) {
            return None;
        }
        Some(Self {
            url: url.to_owned(),
            title,
            description,
            thumbnail: Arc::default(),
            picture: None,
            picture_size: None,
            video: false,
        })
    }

    #[must_use]
    pub fn with_thumbnail(mut self, jpeg: Option<&[u8]>) -> Self {
        self.thumbnail = card_thumbnail(jpeg);
        self
    }

    /// The larger picture and the size its sender gave for it, which is kept
    /// only where a picture could have it.
    #[must_use]
    pub fn with_picture(
        mut self,
        picture: Option<DownloadableMedia>,
        size: Option<(u32, u32)>,
    ) -> Self {
        self.picture_size = size.filter(|_| picture.is_some()).filter(believable);
        self.picture = picture.map(Box::new);
        self
    }

    /// The larger picture is not on the servers any more.
    pub fn picture_is_gone(&mut self) {
        self.picture = None;
        self.picture_size = None;
    }

    /// The address the card opens, which is the one the message shows.
    ///
    /// Found in `text` again rather than trusted from the preview: a card that
    /// names one site and opens another is how a link is disguised.
    pub fn target_in(&self, text: &str) -> Option<String> {
        crate::find_message_links(text)
            .into_iter()
            .find(|link| {
                link.target == self.url || text.get(link.range.clone()) == Some(self.url.as_str())
            })
            .map(|link| link.target)
    }
}

/// The site an address belongs to, without its `www.`.
pub fn link_host(url: &str) -> Option<&str> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    // A browser takes a `\` for a `/`.
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    // What stands before an `@` is a user name, and a favourite disguise.
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    (!host.is_empty()).then_some(host)
}

/// A message's part in a set of photos sent together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlbumPart {
    /// The message that opens the set. It has no picture of its own.
    Header { expected: u32 },
    /// One picture, naming the header it belongs to.
    Item { album_id: String },
}

/// A size a preview's picture may have. Anything else would be a place nobody
/// can fill, or one that fills the window.
fn believable(&(width, height): &(u32, u32)) -> bool {
    const SIDES: std::ops::RangeInclusive<u32> = 16..=10_000;
    let (long, short) = (width.max(height), width.min(height));
    SIDES.contains(&width) && SIDES.contains(&height) && long <= short * 4
}

fn card_thumbnail(jpeg: Option<&[u8]>) -> Arc<Vec<u8>> {
    // JPEG by its first bytes: the field promises one, and what a peer put in
    // it goes to a decoder.
    jpeg.filter(|bytes| {
        bytes.len() <= MAX_CARD_THUMBNAIL_BYTES && bytes.starts_with(&[0xff, 0xd8, 0xff])
    })
    .map(|bytes| Arc::new(bytes.to_vec()))
    .unwrap_or_default()
}

fn one_line(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if out.len() + word.len() >= MAX_CARD_TEXT_BYTES {
            out.push('…');
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

pub(crate) fn no_bytes(bytes: &Arc<Vec<u8>>) -> bool {
    bytes.is_empty()
}

pub(crate) mod shared_bytes {
    use std::sync::Arc;

    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &Arc<Vec<u8>>, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&crate::base64::encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<Vec<u8>>, D::Error> {
        crate::base64::deserialize(from).map(Arc::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 1, 2, 3];

    #[test]
    fn a_place_becomes_coordinates_and_a_map_link() {
        let place = LocationContent::new(-0.5, 13.404954).unwrap();
        assert_eq!(place.coordinates(), "-0.500000, 13.404954");
        assert_eq!(
            place.map_url(),
            "https://www.openstreetmap.org/?mlat=-0.500000&mlon=13.404954#map=16/-0.500000/13.404954"
        );
    }

    #[test]
    fn coordinates_off_the_globe_are_not_a_place() {
        for (lat, lon) in [(91., 0.), (0., -181.), (f64::NAN, 0.), (0., f64::INFINITY)] {
            assert!(LocationContent::new(lat, lon).is_none(), "{lat}, {lon}");
        }
    }

    #[test]
    fn cards_cross_the_wire_and_older_messages_still_decode() {
        let mut message =
            crate::ChatMessage::new_incoming("ID".into(), "a@lid".into(), "text".into());
        let plain = serde_json::to_value(&message).unwrap();
        for field in ["location", "link_preview", "album"] {
            assert!(plain.get(field).is_none(), "{field} costs nothing unused");
        }
        assert_eq!(
            serde_json::from_value::<crate::ChatMessage>(plain).unwrap(),
            message
        );
        message.location = LocationContent::new(1., 2.).map(|l| l.with_thumbnail(Some(JPEG)));
        message.link_preview = LinkPreview::new("https://example.com", "Title", "")
            .map(|p| p.with_thumbnail(Some(JPEG)));
        message.album = Some(AlbumPart::Item {
            album_id: "ALBUM".into(),
        });
        let wire = serde_json::to_string(&message).unwrap();
        assert_eq!(
            serde_json::from_str::<crate::ChatMessage>(&wire).unwrap(),
            message
        );
    }

    #[test]
    fn a_thumbnail_is_a_small_jpeg_or_nothing() {
        let with = |bytes: &[u8]| {
            LinkPreview::new("https://example.com", "t", "")
                .unwrap()
                .with_thumbnail(Some(bytes))
                .thumbnail
                .len()
        };
        assert_eq!(with(JPEG), JPEG.len());
        assert_eq!(with(b"<svg/>"), 0);
        let mut huge = JPEG.to_vec();
        huge.resize(MAX_CARD_THUMBNAIL_BYTES + 1, 0);
        assert_eq!(with(&huge), 0);
    }

    fn stored_picture() -> DownloadableMedia {
        serde_json::from_value(serde_json::json!({
            "direct_path": "/v/link-picture", "media_key": [1], "file_enc_sha256": [2],
            "file_length": 0, "mime_type": "image/jpeg", "duration_secs": null,
            "is_thumbnail": true, "download_type": "link_thumbnail"
        }))
        .unwrap()
    }

    #[test]
    fn a_picture_keeps_a_size_only_if_it_could_have_it() {
        let size = |size| {
            LinkPreview::new("https://example.com", "t", "")
                .unwrap()
                .with_picture(Some(stored_picture()), Some(size))
                .picture_size
        };
        assert_eq!(size((1200, 628)), Some((1200, 628)));
        assert_eq!(size((720, 1280)), Some((720, 1280)));
        for absurd in [
            (0, 0),
            (0, 600),
            (1, 1),
            (100_000, 100_000),
            (4000, 20),
            (u32::MAX, u32::MAX),
        ] {
            assert_eq!(size(absurd), None, "{absurd:?}");
        }
    }

    #[test]
    fn a_larger_picture_crosses_the_wire_and_costs_nothing_unused() {
        let plain = LinkPreview::new("https://example.com", "t", "").unwrap();
        let wire = serde_json::to_value(&plain).unwrap();
        for field in ["picture", "picture_size", "video"] {
            assert!(wire.get(field).is_none(), "{field}");
        }
        let mut rich = plain.with_picture(Some(stored_picture()), Some((1200, 628)));
        rich.video = true;
        let wire = serde_json::to_string(&rich).unwrap();
        assert_eq!(serde_json::from_str::<LinkPreview>(&wire).unwrap(), rich);
        rich.picture_is_gone();
        assert_eq!((rich.picture, rich.picture_size), (None, None));
    }

    #[test]
    fn a_preview_opens_only_an_address_the_message_shows() {
        let preview = LinkPreview::new("https://example.com/a", "Example", "").unwrap();
        assert_eq!(
            preview.target_in("look: https://example.com/a!").as_deref(),
            Some("https://example.com/a")
        );
        assert_eq!(preview.target_in("look: https://example.org/a"), None);
        let bare = LinkPreview::new("www.example.com", "Example", "").unwrap();
        assert_eq!(
            bare.target_in("www.example.com").as_deref(),
            Some("https://www.example.com")
        );
    }

    #[test]
    fn the_host_is_the_one_a_browser_would_open() {
        assert_eq!(
            link_host("https://www.example.com/a?b"),
            Some("example.com")
        );
        assert_eq!(
            link_host("https://bank.example@evil.example/x"),
            Some("evil.example")
        );
        assert_eq!(link_host("https://"), None);
    }

    #[test]
    fn a_preview_with_nothing_to_say_is_none_and_text_is_bounded() {
        assert!(LinkPreview::new("https://example.com", " \n ", "").is_none());
        let long = "word ".repeat(1000);
        let preview = LinkPreview::new("https://example.com", &long, "a\n\nb").unwrap();
        assert!(preview.title.len() <= MAX_CARD_TEXT_BYTES + '…'.len_utf8());
        assert_eq!(preview.description, "a b");
    }
}
