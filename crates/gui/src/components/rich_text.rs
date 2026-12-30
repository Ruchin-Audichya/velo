//! Message text, drawn the way a phone draws it.
//!
//! WhatsApp's markup (`*bold*`, `_italic_`, `~strike~`, `` `code` ``) is
//! formatting on every other client, so a message that shows the markers is
//! showing its working. The rules live in [`velo_core::parse_rich_text`],
//! which is where they belong — they are a property of the text and not of a
//! bubble — and this is the one place that turns the parsed spans into
//! something GPUI paints.
//!
//! Ordinary text takes the cheap path: no markers means no spans or highlight
//! vector, and its shared string is drawn directly while still participating
//! in GPUI's window-scoped text selection.

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    App, FontStyle, FontWeight, HighlightStyle, IntoElement, SharedString, StrikethroughStyle,
    StyledText,
};
use gpui_component::ActiveTheme as _;

use crate::components::emoji_only::{self, EmojiPicture};
use crate::components::rich_text_selection::{MessageSelection, SelectableRichText};
use crate::components::written_text::WrittenText;
use crate::theme::ActiveProductTheme as _;

use velo_core::{
    Emphasis, LinkSpan, find_links_in, guess_mentions, parse_rich_text, short_address,
};

/// What marks a link beside its colour, here and under a preview.
pub(crate) const LINK_WEIGHT: FontWeight = FontWeight(550.);

/// One message's text, parsed once.
///
/// The markup is a property of the text and the text does not change, so
/// deriving it belongs where the rows are built rather than where they are
/// drawn — the same argument [`BubbleIds`](crate::app::BubbleIds) is built
/// on, and a stronger one: a bubble's ids are a `format!` and this is a scan
/// of a peer's message plus the partition it resolves to, run for every
/// visible bubble of every frame.
///
/// What is *not* in here is the appearance. A `HighlightStyle` resolves
/// against the theme and the metrics, both of which can change under a
/// timeline nothing else invalidates — so this holds what the parse answered
/// and [`render_rich_text`] turns that into runs against the theme of the
/// frame that asks.
#[derive(Clone, Default)]
pub struct BubbleText {
    /// What the reader sees: the source with the markup characters removed and
    /// its addresses short.
    text: SharedString,
    /// The same with every address as it was written.
    written: WrittenText,
    pub(super) leading: f32,
    /// The partition, empty for ordinary text — which is the common case, and
    /// the case that then costs one refcount per frame and nothing else.
    ///
    /// Shared rather than owned because a `BubbleProps` is built per visible
    /// row per frame and this travels in it.
    runs: Arc<[(Range<usize>, Emphasis)]>,
    /// The URLs in the parsed text, in order. Empty for text without any —
    /// which is the common case, and the case that then costs one refcount
    /// per frame and nothing else.
    links: Arc<[LinkSpan]>,
    /// What each link opens, shared the same way. Resolved once, here,
    /// rather than once per repaint: turning every target `String` into a
    /// `SharedString` on every frame copied peer-controlled text with the
    /// message length, over and over, for no new information.
    link_targets: Arc<[SharedString]>,
    /// The people tagged, each from the `@` to the end of the name.
    mentions: Arc<[Range<usize>]>,
    /// The pictures of a message that is only emoji and has no bubble.
    emoji: Option<Arc<[EmojiPicture]>>,
    business: Option<Arc<super::message_bubble::business::BusinessText>>,
}

impl BubbleText {
    /// Parse `source` once, for the timeline that will draw it many times.
    pub fn of(source: &str) -> Self {
        Self::with_mentions(source, None)
    }

    /// [`Self::of`], given where `source` tags somebody. `None` is a text that
    /// does not say, where anything that looks like a tag is taken for one.
    fn with_mentions(source: &str, mentions: Option<&[Range<usize>]>) -> Self {
        Self::parsed(source, mentions, None)
    }

    /// `previewed` is the address that a preview over the text stands for.
    fn parsed(source: &str, mentions: Option<&[Range<usize>]>, previewed: Option<&str>) -> Self {
        let rich = parse_rich_text(source);
        // Against the parsed text, not the source: the ranges describe what
        // the reader sees, and the span edges count as boundaries where a
        // removed delimiter stood — see `find_links_in` — so an address
        // starting where formatting ends is still found.
        let mut links = find_links_in(&rich);
        let link_targets: Arc<[SharedString]> = links
            .iter()
            .map(|link| SharedString::from(link.target.as_str()))
            .collect();
        let mut mentions = mentions.map_or_else(
            || guess_mentions(&rich.text),
            |known| rich.locate_mentions(source, known),
        );
        let mut runs = if rich.is_plain() {
            Vec::new()
        } else {
            rich.runs()
        };
        let places = shown_differently(&rich.text, &links, &runs, previewed);
        let (written, text) = if places.is_empty() {
            let text = SharedString::from(rich.text);
            (WrittenText::whole(text.clone()), text)
        } else {
            let (written, shown) = WrittenText::with(rich.text.into(), &places);
            for link in &mut links {
                link.range = written.shown(&link.range);
            }
            links.retain(|link| !link.range.is_empty());
            for (range, _) in &mut runs {
                *range = written.shown(range);
            }
            runs.retain(|(range, _)| !range.is_empty());
            for range in &mut mentions {
                *range = written.shown(range);
            }
            mentions.retain(|range| !range.is_empty());
            (written, shown.into())
        };
        Self {
            leading: crate::theme::metrics::message_leading(&text),
            text,
            written,
            runs: runs.into(),
            links: links.into(),
            link_targets,
            mentions: mentions.into(),
            emoji: None,
            business: None,
        }
    }

    /// Parse every displayed text field once, when a timeline is rebuilt.
    pub fn of_message(message: &velo_core::ChatMessage) -> Self {
        if message.revoked && !crate::labs::hidden_by_delete(message) {
            if message.content.is_empty() {
                return Self::of(crate::tr!(DeletedMark));
            }
            let label = crate::tr!(DeletedWithText);
            let mentions: Option<Vec<_>> = message.mentions.as_ref().map(|mentions| {
                mentions
                    .iter()
                    .map(|span| span.start + label.len()..span.end + label.len())
                    .collect()
            });
            return Self::with_mentions(
                &format!("{label}{}", message.content),
                mentions.as_deref(),
            );
        }
        if message.revoked {
            return Self::of(if message.is_from_me {
                crate::tr!(YouDeletedThisMessage)
            } else {
                crate::tr!(MessageDeleted)
            });
        }
        let previewed = message
            .link_preview
            .as_ref()
            .and_then(|preview| preview.target_in(&message.content));
        let mut parsed = Self::parsed(
            &message.content,
            message.mentions.as_deref(),
            previewed.as_deref(),
        );
        parsed.emoji = emoji_only::of_message(message).map(Into::into);
        parsed.business = message.business.as_ref().map(|business| {
            Arc::new(super::message_bubble::business::BusinessText::new(
                &message.id,
                business,
            ))
        });
        if let Some(business) = &parsed.business {
            parsed.link_targets = parsed
                .link_targets
                .iter()
                .chain(business.link_targets())
                .cloned()
                .collect();
        }
        parsed
    }

    pub(crate) fn business(&self) -> Option<&super::message_bubble::business::BusinessText> {
        self.business.as_deref()
    }

    /// Whether there is anything to draw. The bubble asks before it builds a
    /// text box at all, because a media message routinely has no caption.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Whether the message is only emoji, drawn large and without a bubble.
    pub(crate) fn is_only_emoji(&self) -> bool {
        self.emoji.is_some()
    }

    /// The text as it was written, with formatting markers removed. The
    /// bubble shows its addresses shorter.
    pub fn text(&self) -> &str {
        self.written.text()
    }

    /// What each link opens, in link order. The message menu lists these, so
    /// every address has an equivalent activation route beside the inline
    /// pointer one.
    pub fn link_targets(&self) -> &Arc<[SharedString]> {
        &self.link_targets
    }
}

/// Where `text` is shown with other words: an address is short, and left out
/// where a preview stands for it and it is not part of a sentence. One that
/// was marked as code stays as it is, and so does one that touches a word:
/// without its `https://` the two would read as one site.
fn shown_differently(
    text: &str,
    links: &[LinkSpan],
    runs: &[(Range<usize>, Emphasis)],
    previewed: Option<&str>,
) -> Vec<(Range<usize>, String)> {
    let is_code = |link: &LinkSpan| {
        runs.iter().any(|(range, emphasis)| {
            emphasis.code && range.start < link.range.end && link.range.start < range.end
        })
    };
    let joined = |link: &LinkSpan| {
        let before = text[..link.range.start].chars().next_back();
        let after = text[link.range.end..].chars().next();
        before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '@' | '/'))
            || after.is_some_and(char::is_alphanumeric)
    };
    if let [link] = links
        && previewed == Some(link.target.as_str())
    {
        let before = text[..link.range.start].trim_end();
        let after = text[link.range.end..].trim_start();
        if before.is_empty() || after.is_empty() {
            return vec![(before.len()..text.len() - after.len(), String::new())];
        }
    }
    links
        .iter()
        .filter(|link| !is_code(link) && !joined(link))
        .map(|link| (link.range.clone(), short_address(&link.target)))
        .filter(|(range, short)| text[range.clone()] != **short)
        .collect()
}

/// Message text with its markup applied.
///
/// Returns an element either way: the caller styles size and colour on the
/// parent, and both paths inherit it. `link_ink` colours links and mentions,
/// because only the caller knows which bubble they are read on.
pub fn render_rich_text(
    parsed: &BubbleText,
    selection_key: Arc<str>,
    document_order: u64,
    link_ink: gpui::Hsla,
    cx: &App,
) -> impl IntoElement + use<> {
    render_message_segment(parsed, selection_key.into(), document_order, link_ink, cx)
}

pub(crate) fn render_message_segment(
    parsed: &BubbleText,
    selection_key: MessageSelection,
    document_order: u64,
    link_ink: gpui::Hsla,
    cx: &App,
) -> impl IntoElement + use<> {
    let content = message_segment(parsed, selection_key, document_order, link_ink, cx);
    if !gpui::reads_right_to_left(&parsed.text) {
        if !gpui::right_to_left() {
            return content;
        }
        // Other scripts keep starting at the left in an Arabic window.
        use gpui::{ParentElement as _, Styled as _, div};
        return div().text_left().child(content).into_any_element();
    }
    // Arabic, Hebrew, Persian and Urdu start each line at the right.
    use gpui::{ParentElement as _, Styled as _, div};
    div().text_right().child(content).into_any_element()
}

fn message_segment(
    parsed: &BubbleText,
    selection_key: MessageSelection,
    document_order: u64,
    link_ink: gpui::Hsla,
    cx: &App,
) -> gpui::AnyElement {
    if !parsed.links.is_empty() || !parsed.mentions.is_empty() {
        return render_with_links(parsed, selection_key, document_order, link_ink, cx)
            .into_any_element();
    }
    if parsed.runs.is_empty() {
        let metrics = cx.product().metrics;
        // A single emoji that keeps its bubble, in a reply or a caption, is
        // still larger than text.
        let pictures = match &parsed.emoji {
            Some(emoji) => Some((Arc::clone(emoji), metrics.emoji_alone(emoji.len()))),
            None => EmojiPicture::bundled(&parsed.text)
                .map(|emoji| (Arc::from([emoji]), metrics.text_title() * 1.65)),
        };
        // Keep the cheap plain-text layout while registering the same visible
        // text with GPUI's window selection model.
        let content = SelectableRichText::new(
            "message-text",
            parsed.text.clone(),
            StyledText::new(parsed.text.clone()),
            Vec::new(),
            Arc::default(),
            selection_key,
            document_order,
        )
        .written(&parsed.written);
        if let Some((emoji, size)) = pictures {
            use gpui::{ParentElement as _, Styled as _, div};
            // Keep the real text and selection hit target over the artwork.
            return div()
                .relative()
                .flex()
                .flex_shrink_0()
                .gap(metrics.space_xs())
                .children(emoji.iter().map(|emoji| emoji.draw(size)))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(size * 0.75)
                        .line_height(size)
                        .child(content.drawn_elsewhere()),
                )
                .into_any_element();
        }
        return content.into_any_element();
    }

    let runs = &parsed.runs;
    let text: SharedString = parsed.text.clone();
    let mono = cx.theme().mono_font_family.clone();
    let metrics = cx.product().metrics;
    // Two passes over the same partition, because GPUI takes the font family
    // apart from the rest of the style: highlights resolve against the
    // inherited text style, family overrides are applied at layout.
    let code: Vec<_> = runs
        .iter()
        .filter(|(_, emphasis)| emphasis.code)
        .map(|(range, _)| (range.clone(), mono.clone()))
        .collect();
    let highlights: Vec<_> = runs
        .iter()
        .map(|(range, emphasis)| (range.clone(), style_for(*emphasis, metrics)))
        .collect();

    SelectableRichText::new(
        "message-text",
        text.clone(),
        StyledText::new(text)
            .with_highlights(highlights)
            .with_font_family_overrides(code),
        Vec::new(),
        Arc::default(),
        selection_key,
        document_order,
    )
    .written(&parsed.written)
    .into_any_element()
}

/// One run's appearance.
///
/// Weight, slant and the strikethrough come from the font; a code run is only
/// a family swap, applied separately. Deliberately no colour of its own: this
/// text is painted on three different grounds (the sent bubble's brand hue,
/// the received bubble, a quote), and a tint chosen here would be checked
/// against none of them.
fn style_for(emphasis: Emphasis, metrics: crate::theme::Metrics) -> HighlightStyle {
    HighlightStyle {
        font_weight: emphasis.bold.then_some(FontWeight::BOLD),
        font_style: emphasis.italic.then_some(FontStyle::Italic),
        strikethrough: emphasis.strikethrough.then(|| StrikethroughStyle {
            thickness: metrics.hairline(),
            color: None,
        }),
        ..Default::default()
    }
}

/// Message text that holds links, in one inline flow.
///
/// A `StyledText` paints but answers no clicks, so the addresses ride along
/// as clickable ranges on the selection-aware inline element instead of
/// becoming elements of their own. Nothing is split into flex children, so a
/// newline before an address starts a line the way it does without one, and a long address
/// wraps the way plain text does rather than overflowing its item into the
/// bubble's `overflow_hidden`. Clicks open the target through `cx.open_url`,
/// which is why this needs no platform split of its own: GPUI answers that
/// on the desktop and in the page alike. Size and colour are inherited from
/// the parent; only the link ink is the caller's.
fn render_with_links(
    parsed: &BubbleText,
    selection_key: MessageSelection,
    document_order: u64,
    ink: gpui::Hsla,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = cx.product().metrics;
    let mono = cx.theme().mono_font_family.clone();
    let text: SharedString = parsed.text.clone();
    // Every emphasis edge and every link edge is a point where the
    // appearance can change; between two adjacent edges it cannot, so each
    // gap is one run. Both partitions arrive sorted and disjoint, which is
    // what keeps the highlights handed to `StyledText` disjoint too: two
    // highlights for one byte is a panic, not a blend.
    let mut edges = Vec::with_capacity(parsed.runs.len() * 2 + parsed.links.len() * 2 + 2);
    edges.push(0);
    edges.push(text.len());
    for (range, _) in parsed.runs.iter() {
        edges.push(range.start);
        edges.push(range.end);
    }
    for link in parsed.links.iter() {
        edges.push(link.range.start);
        edges.push(link.range.end);
    }
    for mention in parsed.mentions.iter() {
        edges.push(mention.start);
        edges.push(mention.end);
    }
    edges.sort_unstable();
    edges.dedup();
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut code: Vec<(Range<usize>, SharedString)> = Vec::new();
    let mut run_ix = 0;
    let mut link_ix = 0;
    for cell in edges.windows(2) {
        let (start, end) = (cell[0], cell[1]);
        if start == end {
            continue;
        }
        while run_ix < parsed.runs.len() && parsed.runs[run_ix].0.end <= start {
            run_ix += 1;
        }
        while link_ix < parsed.links.len() && parsed.links[link_ix].range.end <= start {
            link_ix += 1;
        }
        let emphasis = match parsed.runs.get(run_ix) {
            Some((range, emphasis)) if range.start < end && range.end > start => *emphasis,
            _ => Emphasis::default(),
        };
        let linked = parsed
            .links
            .get(link_ix)
            .is_some_and(|link| link.range.start <= start && start < link.range.end);
        let mentioned = parsed
            .mentions
            .iter()
            .any(|range| range.start <= start && start < range.end);
        if emphasis.is_plain() && !linked && !mentioned {
            continue;
        }
        if linked {
            highlights.push((start..end, link_style(emphasis, metrics, ink)));
        } else if mentioned {
            let mut style = style_for(emphasis, metrics);
            style.color = Some(ink);
            style.font_weight = Some(FontWeight::SEMIBOLD);
            highlights.push((start..end, style));
        } else {
            highlights.push((start..end, style_for(emphasis, metrics)));
        }
        if emphasis.code {
            code.push((start..end, mono.clone()));
        }
    }
    let styled = StyledText::new(text.clone())
        .with_highlights(highlights)
        .with_font_family_overrides(code);
    let ranges: Vec<Range<usize>> = parsed.links.iter().map(|link| link.range.clone()).collect();
    // A refcount per frame, not a copy per target: the strings were shared
    // when the bubble was parsed.
    let targets = parsed.link_targets.clone();
    // The single formatted layout remains intact for wrapping and selection;
    // the adapter dispatches a click only when the pointer did not drag.
    SelectableRichText::new(
        "message-text",
        text,
        styled,
        ranges,
        targets,
        selection_key,
        document_order,
    )
    .written(&parsed.written)
}

/// One run's appearance inside a link: its own emphasis in the link's ink, and
/// a little heavier than the words around it.
fn link_style(
    emphasis: Emphasis,
    metrics: crate::theme::Metrics,
    ink: gpui::Hsla,
) -> HighlightStyle {
    let style = style_for(emphasis, metrics);
    HighlightStyle {
        color: Some(ink),
        font_weight: style.font_weight.or(Some(LINK_WEIGHT)),
        ..style
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{
        AppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement, Modifiers,
        MouseButton, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, point,
        px,
    };

    use gpui::prelude::FluentBuilder as _;

    use gpui_component::ActiveTheme as _;

    use super::{BubbleText, render_rich_text};

    #[test]
    fn mixed_script_paragraphs_allow_room_for_stacked_marks() {
        let compact = BubbleText::of("Até amanhã 👋").leading;
        for source in ["Hi नमस्ते", "*हिन्दी* and English", "مرحبًا"]
        {
            assert!(BubbleText::of(source).leading > compact);
        }
    }

    /// What is coloured is the name that went in, not the text up to the next
    /// space, and nothing else where the message lists its tags.
    #[test]
    fn a_tag_is_coloured_to_the_end_of_the_name() {
        let named = velo_core::name_mentions(
            "*oi* @9991 e @9992, até @amanhã",
            &[("9991", "Cardinal Hills"), ("9992", "Ana 🌿 O'Neil Lima")],
            false,
            false,
        );
        let mut message = velo_core::ChatMessage::new_outgoing("m".into(), named.text);
        message.mentions = named.mentions;
        let tags = |message: &velo_core::ChatMessage| {
            let parsed = BubbleText::of_message(message);
            parsed
                .mentions
                .iter()
                .map(|span| parsed.text[span.clone()].to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(tags(&message), ["@Cardinal Hills", "@Ana 🌿 O'Neil Lima"]);

        message.mentions = Some(Vec::new());
        assert!(tags(&message).is_empty());

        // Nothing says whom this one tags, so it is still a guess.
        message.mentions = None;
        assert_eq!(tags(&message), ["@Cardinal", "@Ana", "@amanhã"]);
    }

    /// Links are resolved where the rows are built, beside the markup — so a
    /// frame hands out ranges rather than scanning the peer's text again.
    #[test]
    fn links_are_detected_once_per_bubble() {
        let plain = BubbleText::of("nothing to open here");
        assert!(plain.links.is_empty());

        let linked = BubbleText::of("see https://example.com/x now");
        assert_eq!(linked.links.len(), 1);
        assert_eq!(&linked.text[linked.links[0].range.clone()], "example.com/x");
        assert_eq!(linked.links[0].target, "https://example.com/x");

        let bare = BubbleText::of("try www.example.com/a");
        assert_eq!(bare.links.len(), 1);
        assert_eq!(bare.links[0].target, "https://www.example.com/a");
    }

    /// Markup is stripped before detection runs, so the ranges describe what
    /// the reader sees rather than what the sender typed.
    #[test]
    fn links_line_up_with_the_parsed_text() {
        let parsed = BubbleText::of("*look* at https://example.com/x!");
        assert_eq!(parsed.text, "look at example.com/x!");
        assert_eq!(parsed.text(), "look at https://example.com/x!");
        assert_eq!(parsed.links.len(), 1);
        assert_eq!(&parsed.text[parsed.links[0].range.clone()], "example.com/x");
    }

    /// Markup characters inside an address are address characters, not
    /// formatting: the parser leaves them alone, so the target is exactly
    /// what the sender wrote rather than the address with pieces missing.
    #[test]
    fn link_targets_keep_markup_characters_inside_the_address() {
        let parsed = BubbleText::of("see https://example.com/foo_bar_baz now");
        assert_eq!(parsed.links.len(), 1);
        assert_eq!(
            &parsed.text[parsed.links[0].range.clone()],
            "example.com/foo_bar_baz"
        );
        assert_eq!(parsed.links[0].target, "https://example.com/foo_bar_baz");
    }

    /// A marker around an address styles the address without joining it:
    /// the target is exactly what the sender wrote.
    #[test]
    fn markup_around_a_link_styles_it_and_keeps_the_target() {
        for (source, flag) in [
            ("*https://example.com*", "bold"),
            ("_https://example.com_", "italic"),
            ("~https://example.com~", "strike"),
            ("`https://example.com`", "code"),
        ] {
            let parsed = BubbleText::of(source);
            // Code is shown as it was written.
            let shown = if flag == "code" {
                "https://example.com"
            } else {
                "example.com"
            };
            assert_eq!(parsed.text, shown, "for {source:?}");
            assert_eq!(parsed.links.len(), 1, "for {source:?}");
            assert_eq!(
                &parsed.text[parsed.links[0].range.clone()],
                shown,
                "for {source:?}"
            );
            assert_eq!(
                parsed.links[0].target, "https://example.com",
                "for {source:?}"
            );
            assert_eq!(parsed.runs.len(), 1, "for {source:?}: {:?}", parsed.runs);
            let emphasis = parsed.runs[0].1;
            assert!(
                match flag {
                    "bold" => emphasis.bold,
                    "italic" => emphasis.italic,
                    "strike" => emphasis.strikethrough,
                    _ => emphasis.code,
                },
                "for {source:?}: {emphasis:?}"
            );
        }
    }

    /// The wrapped address keeps the markers inside it: they are address
    /// characters, not formatting.
    #[test]
    fn a_wrapped_link_keeps_markers_inside_the_address() {
        let parsed = BubbleText::of("*https://example.com/foo_bar_baz*");
        assert_eq!(parsed.text, "example.com/foo_bar_baz");
        assert_eq!(parsed.links.len(), 1);
        assert_eq!(parsed.links[0].target, "https://example.com/foo_bar_baz");
        assert_eq!(parsed.runs.len(), 1);
        assert!(parsed.runs[0].1.bold);
    }

    /// A newline ends the line even when an address follows it: detection
    /// runs over the whole text, and the single inline flow draws it.
    #[test]
    fn a_link_after_a_newline_is_still_one_link() {
        let parsed = BubbleText::of("before\nhttps://example.com");
        assert_eq!(parsed.links.len(), 1);
        assert_eq!(&parsed.text[parsed.links[0].range.clone()], "example.com");
        assert_eq!(parsed.links[0].target, "https://example.com");
    }

    /// Removing the closing marker joins the label to the address, where it
    /// reads as the middle of a word. The span edge marks where the
    /// delimiter stood, so detection still sees the boundary and the
    /// address stays clickable.
    #[test]
    fn a_link_right_after_formatted_text_is_still_a_link() {
        let parsed = BubbleText::of("*label*https://example.com");
        assert_eq!(parsed.text, "labelhttps://example.com");
        assert_eq!(parsed.links.len(), 1);
        assert_eq!(
            &parsed.text[parsed.links[0].range.clone()],
            "https://example.com"
        );
        assert_eq!(parsed.links[0].target, "https://example.com");
        assert_eq!(parsed.link_targets().len(), 1);
        assert_eq!(parsed.link_targets()[0], "https://example.com");
    }

    /// A closer followed by text ends the address at the closer: the marker
    /// must not leak into the target the click opens.
    #[test]
    fn a_link_closer_followed_by_text_does_not_join_the_target() {
        let parsed = BubbleText::of("*https://example.com*x");
        assert_eq!(parsed.text, "https://example.comx");
        assert_eq!(parsed.links.len(), 1);
        assert_eq!(
            &parsed.text[parsed.links[0].range.clone()],
            "https://example.com"
        );
        assert_eq!(parsed.links[0].target, "https://example.com");
        assert!(!parsed.links[0].target.contains('*'));
        assert_eq!(parsed.runs.len(), 1);
        assert!(parsed.runs[0].1.bold);
    }

    /// The shared targets travel with the parsed links: one entry per link,
    /// in order, holding exactly what the click opens. The repaint path
    /// clones this `Arc`, never the strings, so this is also what the menu
    /// lists without rescanning.
    #[test]
    fn link_targets_are_shared_once_per_bubble() {
        let plain = BubbleText::of("nothing to open here");
        assert!(plain.link_targets().is_empty());

        let parsed = BubbleText::of("see https://one.example/x and http://two.example/y");
        assert_eq!(parsed.links.len(), 2);
        let targets = parsed.link_targets();
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0], "https://one.example/x");
        assert_eq!(targets[1], "http://two.example/y");
        assert_eq!(targets[0].as_str(), parsed.links[0].target.as_str());
        assert_eq!(targets[1].as_str(), parsed.links[1].target.as_str());
    }

    fn with_preview(content: &str, url: &str) -> BubbleText {
        let mut message = velo_core::ChatMessage::new_incoming(
            "m".into(),
            "peer@example.invalid".into(),
            content.into(),
        );
        message.link_preview = velo_core::LinkPreview::new(url, "The harbour walk", "");
        BubbleText::of_message(&message)
    }

    /// The preview stands for an address at the start or the end. In a
    /// sentence, beside another one or without its preview it stays.
    #[test]
    fn an_address_is_left_out_where_its_preview_stands_for_it() {
        const URL: &str = "https://harbourwalk.example/routes/2026/round?from=chat";
        const SHORT: &str = "harbourwalk.example/routes/…";
        for (content, shown) in [
            ("{}", ""),
            ("  {}\n", ""),
            ("Shall we take this one? {}", "Shall we take this one?"),
            ("Shall we?\n\n{}", "Shall we?"),
            ("{} on Sunday *maybe*", "on Sunday maybe"),
            ("Is {} open?", "Is harbourwalk.example/routes/… open?"),
            // The sentence goes on behind it.
            ("See {}.", "See harbourwalk.example/routes/…."),
            (
                "{} or https://lakeside.example/map",
                "harbourwalk.example/routes/… or lakeside.example/map",
            ),
            // Code is shown as it was written.
            (
                "`{}`",
                "https://harbourwalk.example/routes/2026/round?from=chat",
            ),
        ] {
            let content = content.replace("{}", URL);
            let parsed = with_preview(&content, URL);
            assert_eq!(parsed.text, shown, "{content}");
            assert_eq!(parsed.is_empty(), shown.is_empty());
            // What is copied, searched and offered in the menu is all of it.
            assert_eq!(parsed.text(), content.replace(['*', '`'], ""));
            assert_eq!(parsed.link_targets()[0], URL);
            for (link, target) in parsed.links.iter().zip(parsed.link_targets().iter()) {
                assert_eq!(link.target, target.as_str());
            }
        }
        // A preview of an address that is not in the text stands for nothing.
        let text = format!("Look {URL}");
        for preview in ["https://bank.example", "https://harbourwalk.example"] {
            assert_eq!(with_preview(&text, preview).text, format!("Look {SHORT}"));
        }
    }

    /// Without its `https://` an address could join the word before it into
    /// the name of another site.
    #[test]
    fn an_address_that_touches_a_word_keeps_its_scheme() {
        let parsed = BubbleText::of("*my-bank*https://s.example/in");
        assert_eq!(parsed.text, "my-bankhttps://s.example/in");
    }

    #[gpui::test]
    fn a_short_address_is_copied_as_it_was_written(cx: &mut TestAppContext) {
        const TEXT: &str = "Is https://a.example/one/two?from=chat ok";
        let (selected, clipboard, _) = drag_text(TEXT, 1., 390., cx);
        assert_eq!(selected, TEXT);
        assert_eq!(clipboard_text(clipboard).as_deref(), Some(TEXT));
        let (selected, ..) = drag_text(TEXT, 1., 60., cx);
        assert_eq!(selected, "Is https://a.example/one/two?from=chat");
    }

    struct TextSelectionTestView {
        source: &'static str,
        selection_key: Arc<str>,
        focus_handle: FocusHandle,
        show_text: bool,
    }

    impl Render for TextSelectionTestView {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let text = BubbleText::of(self.source);
            div()
                .track_focus(&self.focus_handle)
                .size_full()
                .child(
                    div()
                        .absolute()
                        .size_0()
                        .child(crate::components::rich_text_selection::RetainedSelectionKeepalive),
                )
                .when(self.show_text, |el| {
                    el.child(div().id("message-row").w(px(400.)).h(px(40.)).child(
                        render_rich_text(&text, self.selection_key.clone(), 0, cx.theme().link, cx),
                    ))
                })
        }
    }

    fn drag_text(
        source: &'static str,
        start_x: f32,
        end_x: f32,
        cx: &mut TestAppContext,
    ) -> (String, Option<gpui::ClipboardItem>, Option<String>) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let selected = {
            let mut focus_handle = None;
            let (_, visual) = cx.add_window_view(|window, cx| {
                let view = cx.new(|cx| {
                    let handle = cx.focus_handle();
                    focus_handle = Some(handle.clone());
                    TextSelectionTestView {
                        source,
                        selection_key: Arc::from("test-message"),
                        focus_handle: handle,
                        show_text: true,
                    }
                });
                gpui_component::Root::new(view, window, cx)
            });
            visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                focus_handle.as_ref().unwrap().focus(window, cx);
            });
            visual.simulate_mouse_down(
                point(px(start_x), px(12.)),
                MouseButton::Left,
                Modifiers::default(),
            );
            visual.simulate_mouse_move(
                point(px(end_x), px(12.)),
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            visual.simulate_mouse_up(
                point(px(end_x), px(12.)),
                MouseButton::Left,
                Modifiers::default(),
            );
            let selected = visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                gpui_base::TextSelection::selected_text(window, cx)
            });
            visual.dispatch_action(gpui_component::input::Copy);
            selected
        };
        (selected, cx.read_from_clipboard(), cx.opened_url())
    }

    fn click_text(source: &'static str, x: f32, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        {
            let mut focus_handle = None;
            let (_, visual) = cx.add_window_view(|window, cx| {
                let view = cx.new(|cx| {
                    let handle = cx.focus_handle();
                    focus_handle = Some(handle.clone());
                    TextSelectionTestView {
                        source,
                        selection_key: Arc::from("test-message"),
                        focus_handle: handle,
                        show_text: true,
                    }
                });
                gpui_component::Root::new(view, window, cx)
            });
            visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                focus_handle.as_ref().unwrap().focus(window, cx);
            });
            visual.simulate_mouse_down(
                point(px(x), px(12.)),
                MouseButton::Left,
                Modifiers::default(),
            );
            visual.simulate_mouse_move(
                point(px(x + 1.), px(12.)),
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            // The press requests a repaint; link activation must survive the
            // fresh element built before release and tolerate one-pixel jitter.
            visual.update(|window, cx| window.draw(cx).clear(cx));
            visual.simulate_mouse_up(
                point(px(x), px(12.)),
                MouseButton::Left,
                Modifiers::default(),
            );
        }
        cx.opened_url()
    }

    fn drag_link_away_and_back(cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        {
            let mut focus_handle = None;
            let (_, visual) = cx.add_window_view(|window, cx| {
                let view = cx.new(|cx| {
                    let handle = cx.focus_handle();
                    focus_handle = Some(handle.clone());
                    TextSelectionTestView {
                        source: "alpha https://example.invalid",
                        selection_key: Arc::from("test-message"),
                        focus_handle: handle,
                        show_text: true,
                    }
                });
                gpui_component::Root::new(view, window, cx)
            });
            visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                focus_handle.as_ref().unwrap().focus(window, cx);
            });
            visual.simulate_mouse_down(
                point(px(80.), px(12.)),
                MouseButton::Left,
                Modifiers::default(),
            );
            visual.simulate_mouse_move(
                point(px(105.), px(12.)),
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            visual.simulate_mouse_move(
                point(px(80.), px(12.)),
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            visual.simulate_mouse_up(
                point(px(80.), px(12.)),
                MouseButton::Left,
                Modifiers::default(),
            );
        }
        cx.opened_url()
    }

    fn clipboard_text(item: Option<gpui::ClipboardItem>) -> Option<String> {
        item?.entries.into_iter().find_map(|entry| match entry {
            gpui::ClipboardEntry::String(text) => Some(text.text),
            _ => None,
        })
    }

    #[gpui::test]
    fn plain_message_text_can_be_partially_selected_and_copied(cx: &mut TestAppContext) {
        let (selected, clipboard, _) = drag_text("alpha beta", 1., 58., cx);
        assert_eq!(selected, "alpha ");
        // GPUI's root copy action trims the selection's outer whitespace.
        assert_eq!(clipboard_text(clipboard).as_deref(), Some("alpha"));
    }

    #[gpui::test]
    fn selected_text_survives_a_virtualized_row_remount(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let mut focus_handle = None;
        let mut selection_view = None;
        let (_, visual) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let handle = cx.focus_handle();
                focus_handle = Some(handle.clone());
                TextSelectionTestView {
                    source: "alpha beta",
                    selection_key: Arc::from("test-message"),
                    focus_handle: handle,
                    show_text: true,
                }
            });
            selection_view = Some(view.clone());
            gpui_component::Root::new(view, window, cx)
        });
        visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            focus_handle.as_ref().unwrap().focus(window, cx);
        });
        visual.simulate_mouse_down(
            point(px(1.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        visual.simulate_mouse_move(
            point(px(58.), px(12.)),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        visual.simulate_mouse_up(
            point(px(58.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        assert_eq!(
            visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                gpui_base::TextSelection::selected_text(window, cx)
            }),
            "alpha "
        );

        visual.update(|window, cx| {
            selection_view.as_ref().unwrap().update(cx, |view, cx| {
                view.show_text = false;
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        assert_eq!(
            visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                gpui_base::TextSelection::selected_text(window, cx)
            }),
            "alpha "
        );
        visual.update(|window, cx| {
            selection_view.as_ref().unwrap().update(cx, |view, cx| {
                view.show_text = true;
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        assert_eq!(
            visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                gpui_base::TextSelection::selected_text(window, cx)
            }),
            "alpha "
        );
    }

    #[gpui::test]
    fn formatted_message_selection_copies_visible_text_without_markers(cx: &mut TestAppContext) {
        let (selected, clipboard, _) = drag_text("*alpha* beta", 1., 58., cx);
        assert_eq!(selected, "alpha ");
        assert_eq!(clipboard_text(clipboard).as_deref(), Some("alpha"));
    }

    #[gpui::test]
    fn message_selection_preserves_unicode_boundaries(cx: &mut TestAppContext) {
        let source = "café 😀 e\u{301}";
        let (selected, clipboard, _) = drag_text(source, 1., 380., cx);
        assert_eq!(selected, source);
        assert_eq!(clipboard_text(clipboard).as_deref(), Some(source));
    }

    #[gpui::test]
    fn dragging_over_a_link_selects_text_instead_of_opening_it(cx: &mut TestAppContext) {
        let (selected, _, opened_url) = drag_text("alpha https://example.invalid", 1., 90., cx);
        assert!(!selected.is_empty());
        assert_eq!(opened_url, None);
    }

    #[gpui::test]
    fn clicking_a_message_link_still_opens_it(cx: &mut TestAppContext) {
        assert_eq!(
            click_text("alpha https://example.invalid", 80., cx).as_deref(),
            Some("https://example.invalid")
        );
    }

    #[gpui::test]
    fn dragging_a_link_away_and_back_does_not_open_it(cx: &mut TestAppContext) {
        assert_eq!(drag_link_away_and_back(cx), None);
    }

    /// A stopwatch rather than an assertion: what a conversation pays to
    /// re-derive text nothing changed, and what it pays now that it does not.
    ///
    /// The first number is what a frame cost while `render_rich_text` parsed
    /// its source — every visible bubble, every frame. The second is what the
    /// same frame costs against [`BubbleText`], which the timeline resolved
    /// when it built the rows. `cargo test -p velo-gui -- --ignored
    /// --nocapture per_frame_text_costs`
    #[test]
    #[ignore = "a measurement, not an assertion"]
    fn per_frame_text_costs() {
        use super::BubbleText;

        const BUBBLES: usize = 40;
        const FRAMES: usize = 100;

        let plain = "thanks, that works for me";
        let marked = "*thanks*, that _works_ for me, see `run.sh`";

        for (what, source) in [("plain", plain), ("marked", marked)] {
            let started = wacore::time::Instant::now();
            let mut runs = 0;
            for _ in 0..FRAMES {
                for _ in 0..BUBBLES {
                    runs += velo_core::parse_rich_text(source).runs().len();
                }
            }
            let parsing = started.elapsed();

            // What the rows hold, resolved once — and then handed to a bubble
            // the way the list hands it, which is a clone per visible row.
            let parsed: Vec<BubbleText> = (0..BUBBLES).map(|_| BubbleText::of(source)).collect();
            let started = wacore::time::Instant::now();
            let mut held = 0;
            for _ in 0..FRAMES {
                for text in &parsed {
                    held += std::hint::black_box(text.clone()).runs.len();
                }
            }
            let handing = started.elapsed();

            println!(
                "{what}: {BUBBLES} bubbles x {FRAMES} frames: parsing {parsing:?} \
                 ({:?} per frame, {runs} runs) -> handing out {handing:?} ({:?} per frame, \
                 {held} runs)",
                parsing / FRAMES as u32,
                handing / FRAMES as u32,
            );
        }

        let started = wacore::time::Instant::now();
        let mut callable = 0;
        for _ in 0..FRAMES {
            callable += usize::from(
                "5521999999999@s.whatsapp.net"
                    .parse::<wacore_binary::jid::Jid>()
                    .is_ok(),
            );
        }
        println!(
            "header JID: {FRAMES} frames: {:?} ({:?} per frame, {callable} parsed)",
            started.elapsed(),
            started.elapsed() / FRAMES as u32
        );
    }
}
