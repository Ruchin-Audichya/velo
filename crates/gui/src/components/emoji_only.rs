//! Messages that are nothing but a few emoji. They are drawn large and without
//! a bubble.

use gpui::{IntoElement, ParentElement as _, Pixels, SharedString, Styled as _, div};
use velo_core::ChatMessage;

use super::{emoji_art, emoji_grid};

/// With more emoji than this a message keeps its bubble and the text size.
const MOST: usize = 3;

const JOINER: char = '\u{200d}';
const TEXT_STYLE: char = '\u{fe0e}';
const PICTURE_STYLE: char = '\u{fe0f}';
const KEYCAP: char = '\u{20e3}';

/// One emoji as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct EmojiPicture {
    text: SharedString,
    /// Its bundled picture. An emoji newer than those is drawn by the font.
    index: Option<usize>,
}

impl EmojiPicture {
    /// The emoji a text is, when it has a bundled picture.
    pub(super) fn bundled(text: &SharedString) -> Option<Self> {
        emoji_grid::glyph_index(text).map(|index| Self {
            text: text.clone(),
            index: Some(index),
        })
    }

    pub(super) fn draw(&self, size: Pixels) -> gpui::AnyElement {
        match self.index {
            Some(index) => emoji_art::glyph(index, size).into_any_element(),
            None => div()
                .size(size)
                .flex()
                .items_center()
                .justify_center()
                .text_size(size * 0.75)
                .line_height(size)
                .child(self.text.clone())
                .into_any_element(),
        }
    }
}

/// The emoji of a message that is drawn without a bubble because it has
/// nothing else. A reply keeps its bubble for the quote.
pub(super) fn of_message(message: &ChatMessage) -> Option<Vec<EmojiPicture>> {
    if message.revoked
        || message.system.is_some()
        || message.media.is_some()
        || message.quoted.is_some()
        || !message.forwarded.is_no()
        || message.poll.is_some()
        || message.business.is_some()
        || message.location.is_some()
    {
        return None;
    }
    emoji_only(&message.content)
}

/// The emoji of a text that is one to [`MOST`] of them and nothing else.
fn emoji_only(text: &str) -> Option<Vec<EmojiPicture>> {
    let mut found = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let (emoji, after) = rest.split_at(first_cluster(rest)?);
        if found.len() == MOST {
            return None;
        }
        found.push(picture(emoji)?);
        rest = after.trim_start();
    }
    (!found.is_empty()).then_some(found)
}

/// How many bytes the first character takes with all that belongs to it: skin
/// tones, joined people, the second half of a flag.
fn first_cluster(text: &str) -> Option<usize> {
    let mut chars = text.char_indices();
    let (_, first) = chars.next()?;
    if is_flag_half(first) {
        let (at, second) = chars.next()?;
        return is_flag_half(second).then(|| at + second.len_utf8());
    }
    let mut end = first.len_utf8();
    let mut joined = false;
    for (at, c) in chars {
        // The lowest partner of a joiner is an arrow, in a head that shakes.
        let belongs = (joined && c >= '\u{2190}')
            || is_skin_tone(c)
            || matches!(c, JOINER | TEXT_STYLE | PICTURE_STYLE | KEYCAP)
            // The letters of a region's flag, such as Scotland's.
            || matches!(c, '\u{e0020}'..='\u{e007f}');
        if !belongs {
            break;
        }
        joined = c == JOINER;
        end = at + c.len_utf8();
    }
    Some(end)
}

fn picture(emoji: &str) -> Option<EmojiPicture> {
    let first = emoji.chars().next()?;
    let alone = emoji.len() == first.len_utf8();
    // Nearly every message ends here, at its first letter.
    if alone && first < '\u{231a}' || is_skin_tone(first) || emoji.contains(TEXT_STYLE) {
        return None;
    }
    // Arrows, squares and the like are text unless the sender asked for the
    // picture. A heart or a sun is a picture either way.
    let symbol = alone && first < '\u{2600}';
    let index = if symbol {
        emoji_grid::glyph_index(emoji)
    } else {
        emoji_grid::glyph_index_in_any_style(emoji)
    };
    (index.is_some() || is_newer(first)).then(|| EmojiPicture {
        text: emoji.to_owned().into(),
        index,
    })
}

fn is_flag_half(c: char) -> bool {
    matches!(c, '\u{1f1e6}'..='\u{1f1ff}')
}

fn is_skin_tone(c: char) -> bool {
    matches!(c, '\u{1f3fb}'..='\u{1f3ff}')
}

/// Blocks of nothing but emoji, where one without a bundled picture is newer
/// than the bundle, or a combination it does not have.
fn is_newer(c: char) -> bool {
    matches!(c,
        '\u{1f300}'..='\u{1f64f}'
        | '\u{1f680}'..='\u{1f6ff}'
        | '\u{1f900}'..='\u{1f9ff}'
        | '\u{1fa70}'..='\u{1faff}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(text: &str) -> Option<usize> {
        emoji_only(text).map(|emoji| emoji.len())
    }

    #[test]
    fn one_to_three_emoji_and_nothing_else_stand_alone() {
        for (text, expected) in [
            ("😳", 1),
            (" 😂😂 ", 2),
            ("😀 😀\n😀", 3),
            // Skin tones, families, flags and keycaps are one emoji each.
            ("👍🏽", 1),
            ("👨‍👩‍👧", 1),
            ("🇮🇳🇧🇷", 2),
            (
                "🏴\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
                1,
            ),
            ("1️⃣2️⃣", 2),
            ("🏳️‍🌈❤️👩🏽‍💻", 3),
        ] {
            assert_eq!(count(text), Some(expected), "{text:?}");
        }
        for text in [
            "",
            "  ",
            "😀😀😀😀",
            "ok 👍",
            "👍 ok",
            "👍\u{200d}o",
            "*👍*",
            "1",
            "12",
            "#",
            "→",
            "©",
            "▶",
            "✓",
            "नमस्ते",
            "سلام",
            "你好",
            // Half a flag, a skin tone without a hand, and a heart its sender
            // wants as text.
            "🇮",
            "🏽",
            "❤\u{fe0e}",
        ] {
            assert_eq!(count(text), None, "{text:?}");
        }
    }

    #[test]
    fn an_emoji_has_its_picture_however_its_style_is_written() {
        for (text, listed) in [
            ("❤", "❤\u{fe0f}"),
            ("⭐\u{fe0f}", "⭐"),
            ("✌\u{fe0f}🏽", "✌🏽"),
            ("1\u{20e3}", "1\u{fe0f}\u{20e3}"),
            ("❤\u{200d}🔥", "❤\u{fe0f}\u{200d}🔥"),
            ("👁\u{200d}🗨", "👁\u{fe0f}\u{200d}🗨\u{fe0f}"),
            ("©\u{fe0f}", "©\u{fe0f}"),
        ] {
            let index = emoji_grid::glyph_index(listed);
            assert!(index.is_some(), "{listed:?}");
            assert_eq!(emoji_only(text).unwrap()[0].index, index, "{text:?}");
        }
        // A family the bundle lacks is still one emoji, drawn by the font.
        let family = emoji_only("👨🏽‍👩🏽‍👧🏽").unwrap();
        assert_eq!(family.len(), 1);
        assert_eq!(family[0].index, None);
    }

    #[test]
    fn a_reply_and_a_deleted_message_keep_their_bubble() {
        let message = velo_core::fixtures::message("E", velo_core::fixtures::PEER, "😂");
        assert!(of_message(&message).is_some());

        let mut reply = message.clone();
        reply.quoted = Some(velo_core::QuotedMessage {
            message_id: "Q".into(),
            sender: velo_core::fixtures::PEER.into(),
            sender_name: "Mira".into(),
            preview: "Lunch?".into(),
            kind: None,
            media: Default::default(),
            from_status: false,
            from_chat: None,
        });
        assert!(of_message(&reply).is_none());

        let mut deleted = message;
        deleted.revoked = true;
        assert!(of_message(&deleted).is_none());
    }
}
