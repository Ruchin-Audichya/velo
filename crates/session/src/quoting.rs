//! Reading the reply context off an inbound message.
//!
//! WhatsApp carries a quote in the `ContextInfo` attached to whichever body
//! the reply happens to use. The library keeps its exhaustive list of
//! context-carrying variants private, so this walks the bodies a reply is
//! actually ever sent as. Anything outside that set simply renders without a
//! quote bar, which is the same thing that happens when the field is absent.

use velo_core::{QuotedKind, QuotedMedia, QuotedMessage};
use whatsapp_rust::wacore::proto_helpers::MessageExt as _;
use whatsapp_rust::waproto::whatsapp as wa;

/// The reply context on `message`, if it is a reply.
///
/// `message` must already be unwrapped to its base body; the ephemeral and
/// view-once envelopes carry no context of their own.
pub fn quoted_from(message: &wa::Message) -> Option<QuotedMessage> {
    let context = context_info(message)?;
    // A quote needs the original's id to be worth anything: without it there
    // is nothing to jump to and nothing to key the snapshot on.
    let message_id = context.stanza_id.clone()?;
    // The body is optional and the id is not, deliberately: a resend, or a
    // reply to something large, carries the linkage without the original.
    // Dropping the whole quote there left the reply drawn as an ordinary
    // message, with nothing to say it was a reply and nowhere to jump to.
    let original = context
        .quoted_message
        .as_option()
        .map(Original::of)
        .unwrap_or_default();

    let sender = context.participant.clone().unwrap_or_default();
    let place = context.remote_jid.as_deref();
    Some(QuotedMessage {
        message_id,
        // Push names for the quoted author are not in the envelope.
        // `Chat::name_quoted_author` fills this in when the message joins its
        // chat, from the participant map and the original message — which
        // know the current name rather than the one at quoting time.
        sender_name: String::new(),
        sender,
        preview: original.preview,
        kind: original.kind,
        media: original.media,
        from_status: place == Some(velo_core::STATUS_BROADCAST_JID),
        from_chat: place
            .filter(|jid| jid.ends_with("@g.us"))
            .map(str::to_owned),
    })
}

/// Whether `message` says it was passed on, and how far it has come. WhatsApp
/// counts to five and then writes one large number for all that follow.
pub fn forwarded(message: &wa::Message) -> velo_core::Forwarded {
    use velo_core::Forwarded;

    match message.context_info() {
        Some(context) if context.is_forwarded == Some(true) => {
            if context.forwarding_score.unwrap_or(0) >= 5 {
                Forwarded::ManyTimes
            } else {
                Forwarded::Yes
            }
        }
        _ => Forwarded::No,
    }
}

/// What a quote says of the message it quotes.
///
/// Read here for a quote that arrived and for one about to be sent, so both
/// sides of a conversation see the same.
#[derive(Default)]
pub(crate) struct Original {
    pub preview: String,
    pub kind: Option<QuotedKind>,
    pub media: QuotedMedia,
}

impl Original {
    /// `message` with its envelopes: they are what says view once.
    pub(crate) fn of(message: &wa::Message) -> Self {
        let base = velo_chat_store::normalized_message(message);
        let (preview, kind) = quoted_body(message);
        let mut media = quoted_media(base);
        if is_view_once(message) {
            media.thumbnail = Default::default();
        }
        Self {
            preview,
            kind,
            media,
        }
    }
}

/// What a quote says about its original: one text and its kind.
///
/// The text is what the bubble and the chat list say of the same message. It
/// is empty where the kind says it all, and where the envelope carries no
/// original or a poll without its question, which the stored original
/// answers.
pub(crate) fn quoted_body(original: &wa::Message) -> (String, Option<QuotedKind>) {
    use velo_chat_store::MessageKind;
    use wa::message::protocol_message::Type as ProtocolType;

    let base = velo_chat_store::normalized_message(original);
    if base
        .protocol_message
        .as_option()
        .is_some_and(|protocol| protocol.r#type == Some(ProtocolType::REVOKE))
    {
        return (velo_core::DELETED_PLACEHOLDER.to_owned(), None);
    }

    let kind = quoted_kind(base);
    let written = |text: &String| !text.trim().is_empty();
    let text = velo_chat_store::business_content(base)
        .map(|b| b.summary())
        .filter(written)
        .or_else(|| velo_chat_store::sticker_pack_text(base))
        .or_else(|| base.text_content().map(str::to_owned).filter(written))
        .or_else(|| base.get_caption().map(str::to_owned).filter(written))
        .or_else(|| velo_chat_store::shared_contacts_text(base).filter(written))
        .or_else(|| velo_chat_store::location_text(base).filter(written))
        .or_else(|| {
            velo_chat_store::poll_creation_message(base)
                .and_then(|poll| poll.name.clone())
                .filter(written)
        });
    if let Some(text) = text {
        return (text, kind);
    }
    if kind.is_some() || whatsapp_rust::waproto::codec::message_encoded_len(base) == 0 {
        return (String::new(), kind);
    }
    // Unwrapping stops at a view-once envelope only when it came empty.
    let view_once = base.view_once_message.is_set()
        || base.view_once_message_v2.is_set()
        || base.view_once_message_v2_extension.is_set();
    let stored_as = if view_once {
        MessageKind::ViewOnce
    } else {
        MessageKind::of(base)
    };
    (
        velo_chat_store::message_fallback(&stored_as).to_owned(),
        None,
    )
}

/// Whether `message` was sent to be looked at once, by its envelope or by the
/// flag on its body.
pub(crate) fn is_view_once(message: &wa::Message) -> bool {
    let base = velo_chat_store::normalized_message(message);
    message.is_view_once()
        || base.is_view_once()
        || base
            .ptv_message
            .as_option()
            .is_some_and(|note| note.view_once == Some(true))
}

fn quoted_media(message: &wa::Message) -> QuotedMedia {
    if let Some(image) = message.image_message.as_option() {
        QuotedMedia {
            width: image.width,
            height: image.height,
            ..Default::default()
        }
        .with_thumbnail(image.jpeg_thumbnail.as_deref())
    } else if let Some(video) = message
        .video_message
        .as_option()
        .or_else(|| message.ptv_message.as_option())
    {
        QuotedMedia {
            width: video.width,
            height: video.height,
            duration_secs: video.seconds,
            ..Default::default()
        }
        .with_thumbnail(video.jpeg_thumbnail.as_deref())
    } else if let Some(sticker) = message.sticker_message.as_option() {
        QuotedMedia {
            width: sticker.width,
            height: sticker.height,
            ..Default::default()
        }
        .with_thumbnail(sticker.png_thumbnail.as_deref())
    } else if let Some(audio) = message.audio_message.as_option() {
        QuotedMedia {
            duration_secs: audio.seconds,
            ..Default::default()
        }
    } else if let Some(document) = message.document_message.as_option() {
        QuotedMedia {
            file_name: document
                .file_name
                .clone()
                .or_else(|| document.title.clone())
                .filter(|name| !name.is_empty()),
            ..Default::default()
        }
    } else if let Some(preview) = velo_chat_store::link_preview(message) {
        QuotedMedia::of_link(&preview, message.text_content().unwrap_or_default())
    } else {
        QuotedMedia::default()
    }
}

/// The `ContextInfo` on whichever body carries it.
///
/// Ordered by how often a reply uses each: text first, then the media kinds.
fn context_info(message: &wa::Message) -> Option<&wa::ContextInfo> {
    macro_rules! first_context {
        ($($field:ident),+ $(,)?) => {{
            let mut found: Option<&wa::ContextInfo> = None;
            $(
                if found.is_none()
                    && let Some(body) = message.$field.as_option()
                    && let Some(context) = body.context_info.as_option()
                {
                    found = Some(context);
                }
            )+
            found
        }};
    }

    first_context!(
        extended_text_message,
        image_message,
        video_message,
        // A video note is a `VideoMessage` under its own field, and it is a
        // body a reply is really sent as. Left out, a reply recorded as one
        // lost its quote bar and its jump target while the same message's
        // *kind* was already read from here.
        ptv_message,
        audio_message,
        document_message,
        sticker_message,
        sticker_pack_message,
    )
    .or_else(|| {
        velo_chat_store::business_contexts(message)
            .find(|context| context.stanza_id.is_some())
            .or_else(|| velo_chat_store::business_contexts(message).next())
    })
}

fn quoted_kind(message: &wa::Message) -> Option<QuotedKind> {
    if let Some(media) = velo_chat_store::business_media(message) {
        use velo_chat_store::BusinessMedia;
        return match media {
            BusinessMedia::Image(_) | BusinessMedia::Thumbnail(_) => Some(QuotedKind::Image),
            BusinessMedia::Video(_) => Some(QuotedKind::Video),
            BusinessMedia::Document(_) => Some(QuotedKind::Document),
            BusinessMedia::Location(_) => None,
        };
    }
    if message.image_message.is_set() {
        Some(QuotedKind::Image)
    } else if message.video_message.is_set() || message.ptv_message.is_set() {
        Some(QuotedKind::Video)
    } else if message.audio_message.is_set() {
        Some(QuotedKind::Audio)
    } else if message.document_message.is_set() {
        Some(QuotedKind::Document)
    } else if message.sticker_message.is_set() || message.lottie_sticker_message.is_set() {
        Some(QuotedKind::Sticker)
    } else if velo_chat_store::poll_creation_message(message).is_some() {
        Some(QuotedKind::Poll)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Re-exported by waproto because its types permeate the generated API;
    // depending on it directly would mean version-matching that crate exactly.
    use whatsapp_rust::waproto;
    use whatsapp_rust::waproto::whatsapp::message;

    fn text_reply(context: wa::ContextInfo) -> wa::Message {
        {
            let mut constructed: wa::Message = Default::default();
            constructed.extended_text_message = waproto::protobuf::MessageField::some({
                let mut constructed: message::ExtendedTextMessage = Default::default();
                constructed.text = Some("e o áudio?".to_string());
                constructed.context_info = waproto::protobuf::MessageField::some(context);
                constructed
            });
            constructed
        }
    }

    fn quoted_text(text: &str) -> waproto::protobuf::MessageField<wa::Message> {
        waproto::protobuf::MessageField::some({
            let mut constructed: wa::Message = Default::default();
            constructed.conversation = Some(text.to_string());
            constructed
        })
    }

    #[test]
    fn reads_a_text_reply() {
        let message = text_reply({
            let mut constructed: wa::ContextInfo = Default::default();
            constructed.stanza_id = Some("ORIGINAL".to_string());
            constructed.participant = Some("a@s.whatsapp.net".to_string());
            constructed.quoted_message = quoted_text("ping");
            constructed
        });
        let quoted = quoted_from(&message).expect("this is a reply");
        assert_eq!(quoted.message_id, "ORIGINAL");
        assert_eq!(quoted.sender, "a@s.whatsapp.net");
        assert_eq!(quoted.preview, "ping");
        assert_eq!(quoted.kind, None);
    }

    #[test]
    fn a_plain_message_is_not_a_reply() {
        let message = {
            let mut constructed: wa::Message = Default::default();
            constructed.conversation = Some("ping".to_string());
            constructed
        };
        assert!(quoted_from(&message).is_none());
    }

    #[test]
    fn a_message_passed_on_says_so_and_how_often() {
        use velo_core::Forwarded;

        let mut written = wa::Message::default();
        written.conversation = Some("Lunch at one?".into());
        assert_eq!(forwarded(&written), Forwarded::No);
        // What this client and WhatsApp's own send when a message is passed on.
        let mut passed = written.prepare_for_forward();
        assert_eq!(forwarded(&passed), Forwarded::Yes);
        for _ in 0..4 {
            passed = passed.prepare_for_forward();
            assert_eq!(forwarded(&passed), Forwarded::Yes);
        }
        passed = passed.prepare_for_forward();
        assert_eq!(forwarded(&passed), Forwarded::ManyTimes);

        // A picture carries it too.
        let mut photo = wa::Message::default();
        photo.image_message =
            waproto::protobuf::MessageField::some(wa::message::ImageMessage::default());
        assert_eq!(forwarded(&photo), Forwarded::No);
        assert_eq!(forwarded(&photo.prepare_for_forward()), Forwarded::Yes);
    }

    #[test]
    fn context_without_a_stanza_id_yields_no_quote() {
        // Mentions also travel in ContextInfo; that is not a reply, and
        // rendering an empty quote bar for one would be worse than nothing.
        let message = text_reply({
            let mut constructed: wa::ContextInfo = Default::default();
            constructed.mentioned_jid = vec!["a@s.whatsapp.net".to_string()];
            constructed
        });
        assert!(quoted_from(&message).is_none());
    }

    /// A video note is a reply body like any other. `quoted_kind` already
    /// named it; the context lookup did not look at it.
    #[test]
    fn reads_a_reply_sent_as_a_video_note() {
        let message = {
            let mut constructed: wa::Message = Default::default();
            constructed.ptv_message = waproto::protobuf::MessageField::some({
                let mut constructed: message::VideoMessage = Default::default();
                constructed.context_info = waproto::protobuf::MessageField::some({
                    let mut constructed: wa::ContextInfo = Default::default();
                    constructed.stanza_id = Some("ORIGINAL".to_string());
                    constructed.participant = Some("a@s.whatsapp.net".to_string());
                    constructed.quoted_message = quoted_text("ping");
                    constructed
                });
                constructed
            });
            constructed
        };
        let quoted = quoted_from(&message).expect("a video note can be a reply");
        assert_eq!(quoted.message_id, "ORIGINAL");
        assert_eq!(quoted.preview, "ping");
    }

    /// A resend, or a reply to something large, carries the linkage without
    /// the quoted body. The jump target is in hand either way.
    #[test]
    fn a_reply_without_the_quoted_body_keeps_its_jump_target() {
        let message = text_reply({
            let mut constructed: wa::ContextInfo = Default::default();
            constructed.stanza_id = Some("ORIGINAL".to_string());
            constructed.participant = Some("a@s.whatsapp.net".to_string());
            constructed
        });
        let quoted = quoted_from(&message).expect("the linkage is the quote");
        assert_eq!(quoted.message_id, "ORIGINAL");
        assert_eq!(quoted.sender, "a@s.whatsapp.net");
        assert_eq!(quoted.preview, "");
        assert_eq!(quoted.kind, None);
    }

    #[test]
    fn a_quoted_photo_reports_its_kind() {
        let message = text_reply({
            let mut constructed: wa::ContextInfo = Default::default();
            constructed.stanza_id = Some("ORIGINAL".to_string());
            constructed.participant = Some("a@s.whatsapp.net".to_string());
            constructed.quoted_message = waproto::protobuf::MessageField::some({
                let mut constructed: wa::Message = Default::default();
                constructed.image_message =
                    waproto::protobuf::MessageField::some(message::ImageMessage::default());
                constructed
            });
            constructed
        });
        let quoted = quoted_from(&message).unwrap();
        assert_eq!(quoted.kind, Some(QuotedKind::Image));
        assert_eq!(quoted.summary(), "Photo");
    }

    fn poll(question: Option<&str>) -> message::PollCreationMessage {
        let mut poll = message::PollCreationMessage::default();
        poll.name = question.map(str::to_owned);
        poll
    }

    /// Every kind a quote can hold, with the line the quote bar draws.
    #[test]
    fn no_kind_of_original_leaves_the_quote_empty() {
        fn quoting(fill: impl FnOnce(&mut wa::Message)) -> wa::Message {
            let mut original = wa::Message::default();
            fill(&mut original);
            original
        }
        let inside = |original: wa::Message| {
            let mut wrapper = message::FutureProofMessage::default();
            wrapper.message = waproto::protobuf::MessageField::some(original);
            waproto::protobuf::MessageField::some(wrapper)
        };
        let photo = || {
            quoting(|m| {
                m.image_message =
                    waproto::protobuf::MessageField::some(message::ImageMessage::default())
            })
        };

        let cases: Vec<(&str, wa::Message, Option<QuotedKind>, &str)> = vec![
            (
                "text",
                quoting(|m| m.conversation = Some("ping".into())),
                None,
                "ping",
            ),
            ("photo", photo(), Some(QuotedKind::Image), "Photo"),
            (
                "video",
                quoting(|m| {
                    m.video_message = waproto::protobuf::MessageField::some(Default::default())
                }),
                Some(QuotedKind::Video),
                "Video",
            ),
            (
                "video note",
                quoting(|m| {
                    m.ptv_message = waproto::protobuf::MessageField::some(Default::default())
                }),
                Some(QuotedKind::Video),
                "Video",
            ),
            (
                "voice",
                quoting(|m| {
                    m.audio_message = waproto::protobuf::MessageField::some(Default::default())
                }),
                Some(QuotedKind::Audio),
                "Voice message",
            ),
            (
                "document without a caption",
                quoting(|m| {
                    m.document_message = waproto::protobuf::MessageField::some(Default::default())
                }),
                Some(QuotedKind::Document),
                "Document",
            ),
            (
                "sticker",
                quoting(|m| {
                    m.sticker_message = waproto::protobuf::MessageField::some(Default::default())
                }),
                Some(QuotedKind::Sticker),
                "Sticker",
            ),
            (
                "poll",
                quoting(|m| {
                    m.poll_creation_message_v3 =
                        waproto::protobuf::MessageField::some(poll(Some("Which day?")))
                }),
                Some(QuotedKind::Poll),
                "Which day?",
            ),
            (
                "first poll format",
                quoting(|m| {
                    m.poll_creation_message =
                        waproto::protobuf::MessageField::some(poll(Some("Which day?")))
                }),
                Some(QuotedKind::Poll),
                "Which day?",
            ),
            (
                "poll without its question",
                quoting(|m| {
                    m.poll_creation_message_v3 = waproto::protobuf::MessageField::some(poll(None))
                }),
                Some(QuotedKind::Poll),
                "Poll",
            ),
            (
                "contact",
                quoting(|m| {
                    m.contact_message = waproto::protobuf::MessageField::some({
                        let mut contact = message::ContactMessage::default();
                        contact.display_name = Some("Ana".into());
                        contact
                    })
                }),
                None,
                "Ana",
            ),
            (
                "location",
                quoting(|m| {
                    m.location_message = waproto::protobuf::MessageField::some(Default::default())
                }),
                None,
                "Location",
            ),
            (
                "live location",
                quoting(|m| {
                    m.live_location_message =
                        waproto::protobuf::MessageField::some(Default::default())
                }),
                None,
                "Live location",
            ),
            (
                "album",
                quoting(|m| {
                    m.album_message = waproto::protobuf::MessageField::some(Default::default())
                }),
                None,
                "Photo album",
            ),
            (
                "event",
                quoting(|m| {
                    m.event_message = waproto::protobuf::MessageField::some(Default::default())
                }),
                None,
                "Event. Open it in WhatsApp on your phone.",
            ),
            (
                "group invitation",
                quoting(|m| {
                    m.group_invite_message =
                        waproto::protobuf::MessageField::some(Default::default())
                }),
                None,
                "Group invitation. Open it in WhatsApp on your phone.",
            ),
            (
                "product",
                quoting(|m| {
                    m.product_message = waproto::protobuf::MessageField::some(Default::default())
                }),
                None,
                "Product. Open it in WhatsApp on your phone.",
            ),
            (
                "view once",
                quoting(|m| m.view_once_message_v2 = inside(photo())),
                Some(QuotedKind::Image),
                "Photo",
            ),
            (
                "deleted",
                quoting(|m| {
                    m.protocol_message = waproto::protobuf::MessageField::some({
                        let mut revoke = message::ProtocolMessage::default();
                        revoke.r#type = Some(message::protocol_message::Type::REVOKE);
                        revoke
                    })
                }),
                None,
                velo_core::DELETED_PLACEHOLDER,
            ),
            (
                "a kind nobody here knows",
                quoting(|m| {
                    m.call = waproto::protobuf::MessageField::some({
                        let mut call = message::Call::default();
                        call.call_key = Some(vec![1]);
                        call
                    })
                }),
                None,
                "This message is not supported yet. Open it in WhatsApp on your phone.",
            ),
            ("nothing", wa::Message::default(), None, "Message"),
        ];
        for (what, original, kind, line) in cases {
            let message = text_reply({
                let mut constructed: wa::ContextInfo = Default::default();
                constructed.stanza_id = Some("ORIGINAL".to_string());
                constructed.quoted_message = waproto::protobuf::MessageField::some(original);
                constructed
            });
            let quoted = quoted_from(&message).expect(what);
            assert_eq!(quoted.kind, kind, "{what}");
            assert_eq!(quoted.summary(), line, "{what}");
        }
    }

    /// Lists, buttons and templates have words of their own, or say that
    /// there are none; either way the line under the name is not empty.
    #[test]
    fn a_quoted_business_message_is_never_an_empty_line() {
        let empties: [fn(&mut wa::Message); 6] = [
            |m| m.list_message = waproto::protobuf::MessageField::some(Default::default()),
            |m| m.list_response_message = waproto::protobuf::MessageField::some(Default::default()),
            |m| m.buttons_message = waproto::protobuf::MessageField::some(Default::default()),
            |m| {
                m.buttons_response_message =
                    waproto::protobuf::MessageField::some(Default::default())
            },
            |m| m.template_message = waproto::protobuf::MessageField::some(Default::default()),
            |m| m.interactive_message = waproto::protobuf::MessageField::some(Default::default()),
        ];
        for (place, fill) in empties.into_iter().enumerate() {
            let mut original = wa::Message::default();
            fill(&mut original);
            let (text, _) = quoted_body(&original);
            assert!(!text.trim().is_empty(), "business message {place}");
        }
    }

    const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 1, 2, 3];

    fn quoting(original: wa::Message) -> QuotedMessage {
        let mut context = wa::ContextInfo::default();
        context.stanza_id = Some("ORIGINAL".to_string());
        context.quoted_message = waproto::protobuf::MessageField::some(original);
        quoted_from(&text_reply(context)).expect("a reply")
    }

    fn photo() -> message::ImageMessage {
        let mut photo = message::ImageMessage::default();
        photo.jpeg_thumbnail = Some(JPEG.to_vec());
        photo.width = Some(1600);
        photo.height = Some(1000);
        photo
    }

    fn holding(photo: message::ImageMessage) -> wa::Message {
        let mut message = wa::Message::default();
        message.image_message = waproto::protobuf::MessageField::some(photo);
        message
    }

    #[test]
    fn a_quoted_picture_comes_with_its_shape() {
        let image = quoting(holding(photo()));
        assert_eq!(*image.media.thumbnail, JPEG);
        assert_eq!(
            (image.media.width, image.media.height),
            (Some(1600), Some(1000))
        );

        let mut clip = message::VideoMessage::default();
        clip.jpeg_thumbnail = Some(JPEG.to_vec());
        clip.seconds = Some(12);
        clip.caption = Some("The west wall".into());
        for note in [false, true] {
            let mut original = wa::Message::default();
            let field = waproto::protobuf::MessageField::some(clip.clone());
            if note {
                original.ptv_message = field;
            } else {
                original.video_message = field;
            }
            let quoted = quoting(original);
            assert_eq!(quoted.kind, Some(QuotedKind::Video));
            assert_eq!(*quoted.media.thumbnail, JPEG);
            assert_eq!(quoted.media.duration_secs, Some(12));
        }

        let mut sticker = message::StickerMessage::default();
        sticker.png_thumbnail = Some(b"\x89PNG\r\n".to_vec());
        let mut original = wa::Message::default();
        original.sticker_message = waproto::protobuf::MessageField::some(sticker);
        let quoted = quoting(original);
        assert_eq!(quoted.kind, Some(QuotedKind::Sticker));
        assert!(!quoted.media.thumbnail.is_empty());
    }

    #[test]
    fn a_quoted_voice_note_file_and_poll_say_what_they_are() {
        let mut voice = message::AudioMessage::default();
        voice.seconds = Some(14);
        let mut original = wa::Message::default();
        original.audio_message = waproto::protobuf::MessageField::some(voice);
        assert_eq!(quoting(original).summary(), "0:14");

        let mut file = message::DocumentMessage::default();
        file.file_name = Some("Floor plan.pdf".into());
        file.caption = Some("the new one".into());
        let mut original = wa::Message::default();
        original.document_message = waproto::protobuf::MessageField::some(file);
        let quoted = quoting(original);
        assert_eq!(quoted.preview, "the new one");
        assert_eq!(quoted.summary(), "Floor plan.pdf");

        let mut poll = message::PollCreationMessage::default();
        poll.name = Some("Which poster?".into());
        for version in 1..=3 {
            let mut original = wa::Message::default();
            let field = waproto::protobuf::MessageField::some(poll.clone());
            match version {
                1 => original.poll_creation_message = field,
                2 => original.poll_creation_message_v2 = field,
                _ => original.poll_creation_message_v3 = field,
            }
            let quoted = quoting(original);
            assert_eq!(quoted.kind, Some(QuotedKind::Poll));
            assert_eq!(quoted.summary(), "Which poster?");
        }
    }

    #[test]
    fn a_view_once_picture_is_named_and_not_shown() {
        let mut flagged = photo();
        flagged.view_once = Some(true);
        let mut wrapped = wa::Message::default();
        let mut envelope = message::FutureProofMessage::default();
        envelope.message = waproto::protobuf::MessageField::some(holding(photo()));
        wrapped.view_once_message_v2 = waproto::protobuf::MessageField::some(envelope);
        for original in [holding(flagged), wrapped] {
            let quoted = quoting(original);
            assert_eq!(quoted.kind, Some(QuotedKind::Image));
            assert!(quoted.media.thumbnail.is_empty());
        }
    }

    #[test]
    fn a_thumbnail_that_is_no_small_picture_leaves_the_kind() {
        let mut large = JPEG.to_vec();
        large.resize(velo_core::MAX_QUOTE_THUMBNAIL_BYTES + 1, 0);
        for bytes in [large, b"broken".to_vec(), Vec::new()] {
            let mut photo = photo();
            photo.jpeg_thumbnail = Some(bytes);
            let quoted = quoting(holding(photo));
            assert_eq!(quoted.kind, Some(QuotedKind::Image));
            assert!(quoted.media.thumbnail.is_empty());
        }
    }
}
