//! Shared places, link previews and photo albums, read off the stored message.
//!
//! Projected from the protobuf on every read rather than kept in columns of
//! their own, so messages stored before Velo could draw them gain their cards
//! without a migration.

use velo_core::{AlbumPart, LinkPreview, LocationContent};
use waproto::whatsapp as wa;

/// The place a message shares, fixed or live.
pub fn location_content(message: &wa::Message) -> Option<LocationContent> {
    let base = crate::normalized_message(message);
    if let Some(place) = base.location_message.as_option() {
        let mut card = LocationContent::new(place.degrees_latitude?, place.degrees_longitude?)?
            .with_thumbnail(place.jpeg_thumbnail.as_deref());
        card.live = place.is_live.unwrap_or(false);
        return Some(card);
    }
    let place = base.live_location_message.as_option()?;
    let mut card = LocationContent::new(place.degrees_latitude?, place.degrees_longitude?)?
        .with_thumbnail(place.jpeg_thumbnail.as_deref());
    card.live = true;
    Some(card)
}

/// What a shared place reads as: its name, its address and what was written
/// with it. Shared by the bubble, the previews and search.
pub fn location_text(message: &wa::Message) -> Option<String> {
    let base = crate::normalized_message(message);
    let (parts, live) = if let Some(place) = base.location_message.as_option() {
        (
            [
                place.name.as_deref(),
                place.address.as_deref(),
                place.comment.as_deref(),
            ],
            place.is_live.unwrap_or(false),
        )
    } else {
        let place = base.live_location_message.as_option()?;
        ([place.caption.as_deref(), None, None], true)
    };
    let mut lines: Vec<String> = Vec::new();
    for part in parts.into_iter().flatten() {
        let line = crate::display::bounded(Some(part.trim()));
        if !line.is_empty() && !lines.contains(&line) {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        lines.push(if live { "Live location" } else { "Location" }.into());
    }
    Some(lines.join("\n"))
}

/// The preview a text message's sender attached for a link in it.
pub fn link_preview(message: &wa::Message) -> Option<LinkPreview> {
    let text = crate::normalized_message(message)
        .extended_text_message
        .as_option()?;
    let preview = LinkPreview::new(
        text.matched_text.as_deref()?,
        text.title.as_deref().unwrap_or_default(),
        text.description.as_deref().unwrap_or_default(),
    )?;
    Some(preview.with_thumbnail(text.jpeg_thumbnail.as_deref()))
}

/// Whether a message opens a photo album or belongs to one.
///
/// Takes the whole message: which album a picture is in stands on the
/// envelope, and the wrappers around the picture may each carry one.
pub fn album_part(message: &wa::Message) -> Option<AlbumPart> {
    use wa::message_association::AssociationType;

    let mut layer = Some(message);
    // The same budget `normalized_message` gives a malformed nest.
    for _ in 0..32 {
        let Some(current) = layer else { break };
        if let Some(album) = current.album_message.as_option() {
            let expected = album
                .expected_image_count
                .unwrap_or(0)
                .saturating_add(album.expected_video_count.unwrap_or(0));
            return Some(AlbumPart::Header { expected });
        }
        if let Some(association) = current
            .message_context_info
            .as_option()
            .and_then(|context| context.message_association.as_option())
            && association.association_type == Some(AssociationType::MEDIA_ALBUM)
            && let Some(album_id) = association
                .parent_message_key
                .as_option()
                .and_then(|key| key.id.clone())
                .filter(|id| !id.is_empty())
        {
            return Some(AlbumPart::Item { album_id });
        }
        layer = crate::materialize::unwrap_once(current);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use buffa::MessageField;

    fn place() -> wa::Message {
        let mut place = wa::message::LocationMessage::default();
        place.degrees_latitude = Some(48.85837);
        place.degrees_longitude = Some(2.294481);
        place.name = Some("Example Tower".into());
        place.address = Some("1 Example Street".into());
        place.jpeg_thumbnail = Some(vec![0xff, 0xd8, 0xff, 0xe0]);
        let mut message = wa::Message::default();
        message.location_message = MessageField::some(place);
        message
    }

    #[test]
    fn a_place_keeps_its_point_name_address_and_picture() {
        let message = place();
        let card = location_content(&message).unwrap();
        assert_eq!(card.coordinates(), "48.858370, 2.294481");
        assert!(!card.live && !card.thumbnail.is_empty());
        assert_eq!(
            location_text(&message).as_deref(),
            Some("Example Tower\n1 Example Street")
        );
        assert_eq!(
            crate::materialize::extract_text(&message).as_deref(),
            Some("Example Tower\n1 Example Street"),
            "search finds a place by its name"
        );
    }

    #[test]
    fn a_live_place_without_a_caption_still_reads_as_one() {
        let mut live = wa::message::LiveLocationMessage::default();
        live.degrees_latitude = Some(1.);
        live.degrees_longitude = Some(2.);
        let mut message = wa::Message::default();
        message.live_location_message = MessageField::some(live);
        assert!(location_content(&message).unwrap().live);
        assert_eq!(location_text(&message).as_deref(), Some("Live location"));
    }

    #[test]
    fn a_place_without_a_point_has_words_but_no_card() {
        let mut message = place();
        message
            .location_message
            .as_option_mut()
            .unwrap()
            .degrees_latitude = None;
        assert!(location_content(&message).is_none());
        assert!(location_text(&message).unwrap().contains("Example Tower"));
    }

    #[test]
    fn a_link_preview_needs_an_address_and_something_to_say() {
        let mut text = wa::message::ExtendedTextMessage::default();
        text.text = Some("https://example.com".into());
        text.title = Some("Example".into());
        let mut message = wa::Message::default();
        message.extended_text_message = MessageField::some(text);
        assert!(link_preview(&message).is_none(), "a reply is not a preview");
        message
            .extended_text_message
            .as_option_mut()
            .unwrap()
            .matched_text = Some("https://example.com".into());
        let preview = link_preview(&message).unwrap();
        assert_eq!(preview.title, "Example");
        assert_eq!(preview.url, "https://example.com");
    }

    fn picture_in(album: &str) -> wa::Message {
        let mut key = wa::MessageKey::default();
        key.id = Some(album.into());
        let mut association = wa::MessageAssociation::default();
        association.association_type = Some(wa::message_association::AssociationType::MEDIA_ALBUM);
        association.parent_message_key = MessageField::some(key);
        let mut context = wa::MessageContextInfo::default();
        context.message_association = MessageField::some(association);
        let mut message = wa::Message::default();
        message.image_message = MessageField::some(Default::default());
        message.message_context_info = MessageField::some(context);
        message
    }

    #[test]
    fn a_picture_names_its_album_wrapped_or_not() {
        let item = Some(AlbumPart::Item {
            album_id: "ALBUM".into(),
        });
        let picture = picture_in("ALBUM");
        assert_eq!(album_part(&picture), item);
        let mut wrapper = wa::message::FutureProofMessage::default();
        wrapper.message = MessageField::some(picture);
        let mut wrapped = wa::Message::default();
        wrapped.ephemeral_message = MessageField::some(wrapper);
        assert_eq!(album_part(&wrapped), item);
        assert_eq!(album_part(&place()), None);
    }

    #[test]
    fn another_kind_of_association_is_not_an_album() {
        let mut picture = picture_in("PARENT");
        picture
            .message_context_info
            .as_option_mut()
            .unwrap()
            .message_association
            .as_option_mut()
            .unwrap()
            .association_type =
            Some(wa::message_association::AssociationType::HD_IMAGE_DUAL_UPLOAD);
        assert_eq!(album_part(&picture), None);
    }

    #[test]
    fn an_album_header_counts_what_to_expect() {
        let mut album = wa::message::AlbumMessage::default();
        album.expected_image_count = Some(3);
        album.expected_video_count = Some(1);
        let mut message = wa::Message::default();
        message.album_message = MessageField::some(album);
        assert_eq!(
            album_part(&message),
            Some(AlbumPart::Header { expected: 4 })
        );
    }
}
