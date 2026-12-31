//! What a message looks like while it is being answered.
//!
//! The message is in memory, so its own picture, length, poll or file name is
//! used. The quote that is sent is made elsewhere and says what it always did.

use gpui::App;
use velo_core::{AlbumPart, Chat, ChatMessage, MediaContent, MediaType, format_duration};

use super::{WhatsAppApp, single_line};
use crate::components::file_badge::extension_label;
use crate::components::input_area_view::{POLL_BARS, ReplyPicture, ReplyTarget, WAVE_BARS};
use crate::components::message_bubble::audio::resample;

/// A message's text as one line of plain words.
fn words(text: &str) -> String {
    single_line(&velo_core::plain_message_text(text))
}

impl WhatsAppApp {
    pub(super) fn reply_target(&self, chat: &Chat, message: &ChatMessage, cx: &App) -> ReplyTarget {
        if message.revoked || message.system.is_some() {
            return target(ReplyPicture::Words, words(&message.content));
        }
        if let Some(media) = &message.media {
            return self.media_target(chat, message, media, cx);
        }
        if let Some(poll) = &message.poll {
            let voters = poll.votes.iter().filter(|vote| !vote.options.is_empty());
            let total = voters.count().max(1) as f32;
            let shares = (0..poll.options.len().min(POLL_BARS) as u32)
                .map(|option| poll.voters(option).count() as f32 / total)
                .collect();
            return target(ReplyPicture::Poll(shares), words(&poll.question));
        }
        if let Some(place) = &message.location {
            let named = message.content.lines().next().unwrap_or_default().trim();
            // What the store writes for a place without a name.
            let line = match named {
                "Location" => String::new(),
                "Live location" => crate::tr!(LiveLocation).to_owned(),
                _ if place.live && named.is_empty() => crate::tr!(LiveLocation).to_owned(),
                _ => words(named),
            };
            let picture = self.card_image(message).map(|image| image.card_source());
            return target(ReplyPicture::Location(picture), line);
        }
        if let Some(link) = &message.link_preview {
            let picture = self.card_image(message).map(|image| image.card_source());
            let line = if link.title.is_empty() {
                words(&message.content)
            } else {
                single_line(&link.title)
            };
            return target(ReplyPicture::Link(picture), line);
        }
        if !message.is_text
            && message.business.is_none()
            && let Some((name, phone)) = shared_contact(&message.content)
        {
            let jid = format!("{phone}@s.whatsapp.net");
            let picture = ReplyPicture::Contact {
                picture: self.person_picture(&jid),
                identity: jid,
                name: name.to_owned(),
            };
            return target(picture, single_line(name));
        }
        target(ReplyPicture::Words, words(&message.content))
    }

    fn media_target(
        &self,
        chat: &Chat,
        message: &ChatMessage,
        media: &MediaContent,
        cx: &App,
    ) -> ReplyTarget {
        let said = if message.content.trim().is_empty() {
            media.caption.as_deref().unwrap_or_default()
        } else {
            message.content.as_str()
        };
        let said = words(said);
        let length = || {
            media
                .duration_secs
                .filter(|seconds| *seconds > 0)
                .map(format_duration)
                .unwrap_or_default()
        };
        let still = |message: &ChatMessage| {
            // Without its bytes yet it would be an empty place.
            let media = message
                .media
                .as_ref()
                .filter(|media| !media.data.is_empty())?;
            let image = self.get_decoded_image(&message.id, media, cx)?;
            Some(image.tile_source(true))
        };
        match media.media_type {
            MediaType::Image => {
                let front = still(message);
                let back = album_neighbour(chat, message).and_then(still);
                let picture = match (front, back) {
                    (Some(front), Some(back)) => ReplyPicture::Album { front, back },
                    (front, _) => ReplyPicture::Photo(front),
                };
                target(picture, said)
            }
            MediaType::Video => {
                // Its poster until the file is here, and then the frame the
                // player stands on.
                let picture = still(message).or_else(|| {
                    self.video_current_frame(&message.id)
                        .map(gpui::ImageSource::Render)
                });
                let line = if said.is_empty() { length() } else { said };
                target(ReplyPicture::Video(picture), line)
            }
            MediaType::Sticker => {
                let picture = self
                    .get_decoded_image(&message.id, media, cx)
                    .map(|image| image.source(true));
                target(ReplyPicture::Sticker(picture), String::new())
            }
            MediaType::Audio if media.file_name.is_none() => {
                let levels = resample(media.waveform.as_ref().map(|w| w.as_slice()), WAVE_BARS);
                target(ReplyPicture::Voice(levels), length())
            }
            MediaType::Audio | MediaType::Document => {
                let name = media.file_name.as_deref().unwrap_or_default();
                let line = if name.is_empty() {
                    said
                } else {
                    single_line(name)
                };
                let picture = if media.is_audio_attachment() {
                    ReplyPicture::Sound
                } else {
                    ReplyPicture::Document(extension_label(name, &media.mime_type))
                };
                target(picture, line)
            }
        }
    }
}

fn target(picture: ReplyPicture, line: String) -> ReplyTarget {
    ReplyTarget {
        picture,
        line: line.into(),
    }
}

/// Another photo of the set `message` belongs to: the next one, or the one
/// before the last.
fn album_neighbour<'a>(chat: &'a Chat, message: &ChatMessage) -> Option<&'a ChatMessage> {
    let set = |message: &ChatMessage| match &message.album {
        Some(AlbumPart::Item { album_id }) => Some(album_id.clone()),
        _ => None,
    };
    let wanted = set(message)?;
    let photos: Vec<&ChatMessage> = chat
        .messages
        .iter()
        .filter(|other| {
            !other.revoked
                && other
                    .media
                    .as_ref()
                    .is_some_and(|media| media.media_type == MediaType::Image)
                && set(other).is_some_and(|id| id == wanted)
        })
        .collect();
    let at = photos.iter().position(|photo| photo.id == message.id)?;
    photos
        .get(at + 1)
        .or_else(|| at.checked_sub(1).and_then(|before| photos.get(before)))
        .copied()
}

/// The name and the number of a shared contact, which arrives as text: a
/// line with the name, then one with each number.
///
/// Nothing else on the message says that it is one, so a text without a
/// number under the name stays a text.
fn shared_contact(content: &str) -> Option<(&str, String)> {
    let mut lines = content.lines().map(str::trim);
    let name = lines.next().filter(|name| !name.is_empty())?;
    let number = lines.take_while(|line| !line.is_empty()).find_map(|line| {
        let number = line.rsplit_once(':').map_or(line, |(_, number)| number);
        let digits: String = number.chars().filter(char::is_ascii_digit).collect();
        let only_number = number
            .chars()
            .all(|c| c.is_ascii_digit() || " +-().".contains(c));
        (only_number && (6..=15).contains(&digits.len())).then_some(digits)
    })?;
    Some((name, number))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::body::tests::connected_app_fixture;
    use std::sync::Arc;
    use velo_core::{LinkPreview, LocationContent, PollContent, PollVote};

    const JID: &str = "peer@example.invalid";

    fn message(id: &str, text: &str) -> ChatMessage {
        let mut message = ChatMessage::new_incoming(id.into(), JID.into(), text.into());
        message.is_text = false;
        message
    }

    fn with_media(id: &str, text: &str, media: MediaContent) -> ChatMessage {
        let mut message = message(id, text);
        message.media = Some(media);
        message
    }

    fn jpeg(shade: u8) -> Arc<Vec<u8>> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(8, 8, image::Rgb([shade; 3]))
            .write_to(&mut bytes, image::ImageFormat::Jpeg)
            .unwrap();
        Arc::new(bytes.into_inner())
    }

    #[gpui::test]
    fn every_kind_is_shown_as_itself(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        cx.update(|_, cx| {
            let app = app.read(cx);
            let chat = Chat::new(JID.into());
            let of = |message: &ChatMessage| app.reply_target(&chat, message, cx);

            let words = of(&message("words", "Some *bold*\nwords"));
            assert!(matches!(words.picture, ReplyPicture::Words));
            assert_eq!(&*words.line, "Some bold words");

            let photo = MediaContent::image(jpeg(10), "image/jpeg".into(), false);
            let shown = of(&with_media("photo", "", photo));
            assert!(matches!(shown.picture, ReplyPicture::Photo(Some(_))));
            assert!(shown.line.is_empty());

            let absent = MediaContent::image(Arc::default(), "image/x-none".into(), false);
            let shown = of(&with_media("absent", "On the roof", absent));
            assert!(matches!(shown.picture, ReplyPicture::Photo(None)));
            assert_eq!(&*shown.line, "On the roof");

            let shown = of(&with_media(
                "video",
                "",
                MediaContent::video(jpeg(20), Some(24)),
            ));
            assert!(matches!(shown.picture, ReplyPicture::Video(Some(_))));
            assert_eq!(&*shown.line, "0:24");

            let bars = Arc::new((0..64u8).collect::<Vec<_>>());
            let note =
                MediaContent::audio(Arc::default(), "audio/ogg".into(), Some(14), Some(bars));
            let shown = of(&with_media("note", "", note));
            let ReplyPicture::Voice(levels) = &shown.picture else {
                panic!("a voice note has a shape");
            };
            assert_eq!(levels.len(), WAVE_BARS);
            assert!(levels[0] < levels[WAVE_BARS - 1]);
            assert_eq!(&*shown.line, "0:14");

            let file =
                MediaContent::document("application/pdf".into(), Some("Guest list.pdf".into()));
            let shown = of(&with_media("file", "", file));
            assert!(
                matches!(&shown.picture, ReplyPicture::Document(Some(label)) if label == "PDF")
            );
            assert_eq!(&*shown.line, "Guest list.pdf");

            let song = MediaContent::document("audio/mpeg".into(), Some("Demo.mp3".into()));
            let shown = of(&with_media("song", "", song));
            assert!(matches!(shown.picture, ReplyPicture::Sound));

            let mut link = message("link", "See https://www.example.com");
            link.is_text = true;
            link.link_preview = LinkPreview::new("https://www.example.com", "Harbour walk", "");
            let shown = of(&link);
            assert!(matches!(shown.picture, ReplyPicture::Link(None)));
            assert_eq!(&*shown.line, "Harbour walk");

            for (text, line) in [
                ("Harbour steps\n1 Example Street", "Harbour steps"),
                ("Location", ""),
            ] {
                let mut place = message("place", text);
                place.location = LocationContent::new(12.5, 45.25);
                let shown = of(&place);
                assert!(matches!(shown.picture, ReplyPicture::Location(None)));
                assert_eq!(&*shown.line, line);
            }

            let shown = of(&message("contact", "Omar\n+999 555 0100"));
            assert!(
                matches!(&shown.picture, ReplyPicture::Contact { identity, .. }
                    if identity == "9995550100@s.whatsapp.net")
            );
            assert_eq!(&*shown.line, "Omar");
        });
    }

    #[gpui::test]
    fn a_poll_has_the_share_of_its_voters(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        cx.update(|_, cx| {
            let vote = |voter: &str, options: &[u32]| PollVote {
                voter: voter.into(),
                name: None,
                from_me: false,
                options: options.to_vec(),
                at: None,
            };
            let mut poll = message("poll", "");
            poll.poll = Some(PollContent {
                question: "Where to in May?".into(),
                options: ["Sea", "Hills", "City", "Home"].map(String::from).to_vec(),
                selectable_count: 0,
                votes: vec![vote("a", &[0]), vote("b", &[0, 2])],
            });
            let shown = app.read(cx).reply_target(&Chat::new(JID.into()), &poll, cx);
            let ReplyPicture::Poll(shares) = &shown.picture else {
                panic!("a poll has bars");
            };
            assert_eq!(shares, &[1., 0., 0.5]);
            assert_eq!(&*shown.line, "Where to in May?");
        });
    }

    #[gpui::test]
    fn a_photo_of_a_set_stands_over_another(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = connected_app_fixture(cx);
        cx.update(|_, cx| {
            let mut chat = Chat::new(JID.into());
            for (id, set) in [("one", "A"), ("other", "B"), ("two", "A")] {
                let photo = MediaContent::image(jpeg(id.len() as u8), "image/jpeg".into(), false);
                let mut photo = with_media(id, "", photo);
                photo.album = Some(AlbumPart::Item {
                    album_id: set.into(),
                });
                chat.messages.push(photo);
            }
            let beside = |at: usize| album_neighbour(&chat, &chat.messages[at]).map(|m| &*m.id);
            assert_eq!(beside(0), Some("two"));
            assert_eq!(beside(2), Some("one"));
            assert_eq!(beside(1), None);
            let app = app.read(cx);
            let shown = app.reply_target(&chat, &chat.messages[0], cx);
            assert!(matches!(shown.picture, ReplyPicture::Album { .. }));
            let shown = app.reply_target(&chat, &chat.messages[1], cx);
            assert!(matches!(shown.picture, ReplyPicture::Photo(Some(_))));
        });
    }

    #[test]
    fn only_a_name_over_a_number_is_a_contact() {
        assert_eq!(
            shared_contact("Omar\nPhone: +999 555-0100"),
            Some(("Omar", "9995550100".into()))
        );
        for text in ["Omar", "Omar\n", "A form\n12 options", "Omar\n\n999555010"] {
            assert_eq!(shared_contact(text), None, "{text:?}");
        }
    }
}
