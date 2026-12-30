//! Where the parts of a bubble stand: its lines, its time and its quote.

use std::sync::Arc;

use gpui::{
    AppContext as _, Bounds, ParentElement as _, Pixels, Styled as _, VisualTestContext, px,
};
use velo_core::{ChatMessage, MessageStatus, QuotedKind, QuotedMessage, fixtures};

use super::{BubbleProps, render_message_bubble};
use crate::app::link_pictures::LinkPicture;
use crate::app::link_pictures::tests::{jpeg, stored};
use crate::app::{BubbleIds, QuotePicture, WhatsAppApp};
use crate::components::BubbleText;
use crate::responsive::{MobilePanel, ResponsiveLayout};
use crate::retained_image::RetainedImage;
use crate::theme::{ActiveProductTheme as _, Metrics};

#[derive(Clone)]
struct Row {
    message: ChatMessage,
    is_group: bool,
    starts_run: bool,
    ends_run: bool,
    quote_image: Option<QuotePicture>,
    link_picture: Option<LinkPicture>,
    card_image: Option<RetainedImage>,
}

struct Rows {
    app: gpui::Entity<WhatsAppApp>,
    rows: Vec<Row>,
}

impl gpui::Render for Rows {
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
            .children(self.rows.iter().cloned().map(|row| {
                let message = row.message;
                let props = BubbleProps {
                    reaction_at: None,
                    sender_device: None,
                    chat_jid: fixtures::PEER.into(),
                    ids: BubbleIds::of(&message),
                    selection_order: 0,
                    text: BubbleText::of_message(&message),
                    message: Arc::new(message),
                    poll_marks: Default::default(),
                    playing_message_id: None,
                    is_group: row.is_group,
                    is_own_number: false,
                    announcements: false,
                    quoted_sender_is_self: false,
                    quoted_group: None,
                    transcript: None,
                    starts_run: row.starts_run,
                    picture_place: None,
                    in_sight: Default::default(),
                    meets_above: !row.starts_run,
                    meets_below: !row.ends_run,
                    reaction_picker_stickers: None,
                    posting_blocked: None,
                    reaction_stickers: Default::default(),
                    video_poster: None,
                    decoded_image: None,
                    card_image: row.card_image,
                    link_picture: row.link_picture,
                    quote_image: row.quote_image,
                    album: None,
                    files: Vec::new(),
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
                    reaction_faces: Default::default(),
                };
                render_message_bubble(props, self.app.clone(), layout, cx)
            }))
    }
}

/// A message between its neighbours: `run` says whether it starts and ends one.
fn row(message: ChatMessage, run: (bool, bool)) -> Row {
    Row {
        message,
        is_group: false,
        starts_run: run.0,
        ends_run: run.1,
        quote_image: None,
        link_picture: None,
        card_image: None,
    }
}

fn own(id: &str, text: &str) -> ChatMessage {
    let mut message = fixtures::outgoing(id, text);
    message.status = MessageStatus::Read;
    message
}

fn quoting(mut message: ChatMessage, preview: &str, kind: Option<QuotedKind>) -> ChatMessage {
    message.quoted = Some(QuotedMessage {
        message_id: "ORIGINAL".into(),
        sender: fixtures::PEER.into(),
        sender_name: "Mira".into(),
        preview: preview.into(),
        kind,
        media: Default::default(),
        from_status: false,
        from_chat: None,
    });
    message
}

fn draw(rows: Vec<Row>, cx: &mut gpui::TestAppContext) -> (VisualTestContext, Metrics) {
    let metrics = cx.update(|cx| {
        gpui_component::init(cx);
        crate::theme::init(cx);
        cx.product().metrics
    });
    let window = cx.open_window(gpui::size(px(1000.), px(1200.)), |window, cx| {
        let app = cx.new(WhatsAppApp::new);
        let rows = cx.new(|_| Rows { app, rows });
        gpui_component::Root::new(rows, window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    (cx, metrics)
}

fn bounds(cx: &mut VisualTestContext, name: &str, id: &str) -> Bounds<Pixels> {
    let selector: &'static str = format!("{name}-{id}").leak();
    cx.debug_bounds(selector).expect(selector)
}

/// Layout rounds to whole device pixels.
#[track_caller]
fn near(found: Pixels, wanted: Pixels) {
    let apart = f32::from(found - wanted).abs();
    assert!(apart <= 1.0, "{found:?} is not {wanted:?}");
}

#[gpui::test]
fn bubbles_are_near_in_a_run_and_apart_between_writers(cx: &mut gpui::TestAppContext) {
    let (mut cx, m) = draw(
        vec![
            row(own("A", "Ok"), (true, false)),
            row(own("B", "On my way"), (false, false)),
            row(own("C", "Yes"), (false, true)),
            row(fixtures::message("D", fixtures::PEER, "Good"), (true, true)),
        ],
        cx,
    );
    let [a, b, c, d] = ["A", "B", "C", "D"].map(|id| bounds(&mut cx, "msg", id));
    near(b.top() - a.bottom(), m.bubble_gap_grouped());
    near(c.top() - b.bottom(), m.bubble_gap_grouped());
    near(d.top() - c.bottom(), m.bubble_gap_authored());
}

#[gpui::test]
fn the_time_stands_in_the_corner_and_does_not_move_the_words(cx: &mut gpui::TestAppContext) {
    let mut edited = own("EDITED", "Ok");
    edited.edited = true;
    let long = "We finished hanging the prints this morning. ".repeat(6);
    let (mut cx, m) = draw(
        vec![
            row(own("OWN", "Ok"), (true, true)),
            row(
                fixtures::message("PEER", fixtures::PEER, "Ok"),
                (true, true),
            ),
            row(edited, (true, true)),
            row(own("LONG", &long), (true, true)),
        ],
        cx,
    );
    for id in ["OWN", "PEER", "EDITED", "LONG"] {
        let bubble = bounds(&mut cx, "msg", id);
        let words = bounds(&mut cx, "message-text-wrap", id);
        let time = bounds(&mut cx, "time", id);
        near(words.top() - bubble.top(), m.bubble_padding_y());
        near(bubble.bottom() - words.bottom(), m.bubble_padding_bottom());
        near(words.left() - bubble.left(), m.bubble_padding_x());
        near(bubble.right() - time.right(), m.bubble_padding_x());
        near(
            bubble.bottom() - time.bottom(),
            m.bubble_padding_bottom() - m.space_xs(),
        );
        near(time.size.height, m.icon_inline());
        assert!(
            time.left() - words.right() >= m.bubble_padding_x() - px(1.),
            "{id}"
        );
    }
    near(bounds(&mut cx, "msg", "OWN").size.height, px(38.));
}

/// The chips hang over the bubble's edge, but not as far as the figures.
#[gpui::test]
fn a_reaction_leaves_the_time_readable(cx: &mut gpui::TestAppContext) {
    let mut reacted = own("R", "Ok");
    reacted
        .reactions
        .insert("👍".into(), vec![fixtures::PEER.into()]);
    let (mut cx, m) = draw(vec![row(reacted, (true, true))], cx);
    let time = bounds(&mut cx, "time", "R");
    let chip = bounds(&mut cx, "reaction-chip", "R-0");
    let bubble = bounds(&mut cx, "msg", "R");
    assert!(chip.top() >= time.bottom(), "{chip:?} {time:?}");
    near(bubble.right() - chip.right(), m.reaction_inset());
}

#[gpui::test]
fn a_quote_of_each_kind_lies_evenly_in_its_bubble(cx: &mut gpui::TestAppContext) {
    let long = "The map looks good and two more seats are left. ".repeat(12);
    let kinds = [
        ("TEXT", "Lunch?", None),
        ("LONGTEXT", long.as_str(), None),
        ("PHOTO", "", Some(QuotedKind::Image)),
        ("VIDEO", "The west wall", Some(QuotedKind::Video)),
        ("VOICE", "", Some(QuotedKind::Audio)),
        ("FILE", "Floor plan.pdf", Some(QuotedKind::Document)),
        ("STICKER", "", Some(QuotedKind::Sticker)),
        ("POLL", "Which poster?", Some(QuotedKind::Poll)),
        ("EMOJI", "😂", None),
    ];
    let rows = kinds
        .iter()
        .map(|(id, preview, kind)| row(quoting(own(id, "Yes"), preview, *kind), (true, true)))
        .collect();
    let (mut cx, m) = draw(rows, cx);
    for (id, ..) in kinds {
        let bubble = bounds(&mut cx, "msg", id);
        let tile = bounds(&mut cx, "quote-tile", id);
        let line = bounds(&mut cx, "quote-summary", id);
        let words = bounds(&mut cx, "message-text-wrap", id);
        near(tile.left() - bubble.left(), m.quote_inset());
        near(tile.top() - bubble.top(), m.quote_inset());
        near(bubble.right() - tile.right(), m.quote_inset());
        near(words.top() - tile.bottom(), m.quote_gap());
        assert!(line.right() <= tile.right() && line.bottom() <= tile.bottom());
        let height = match id {
            "LONGTEXT" => m.quote_line() * 2.,
            "EMOJI" => m.scaled(26.),
            _ => m.quote_line(),
        };
        near(line.size.height, height);
    }
}

#[gpui::test]
fn a_quote_under_a_name_keeps_its_distances(cx: &mut gpui::TestAppContext) {
    let mut message = quoting(
        fixtures::message("NAMED", fixtures::PEER, "Me"),
        "Who has the ladder?",
        None,
    );
    message.sender_name = Some("Kai".into());
    let mut named = row(message, (true, true));
    named.is_group = true;
    let (mut cx, m) = draw(vec![named], cx);
    let bubble = bounds(&mut cx, "msg", "NAMED");
    let tile = bounds(&mut cx, "quote-tile", "NAMED");
    let name = m.bubble_padding_y() + m.scaled(17.);
    near(tile.top() - bubble.top(), name + m.quote_inset());
    near(tile.left() - bubble.left(), m.quote_inset());
}

/// The picture stands at the tile's end in the shape of the original, and a
/// quote without one keeps nothing free for it.
#[gpui::test]
fn a_quoted_picture_stands_at_the_end_of_its_tile(cx: &mut gpui::TestAppContext) {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(32, 20)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let (good, broken) = (png.into_inner(), b"\x89PNG broken".to_vec());
    let image = Some(QuotedKind::Image);
    let sticker = Some(QuotedKind::Sticker);
    let cases = [
        ("WIDE", image, Some((1600, 1000)), &good, 60., 40.),
        ("TALL", image, Some((1000, 1600)), &good, 30., 40.),
        ("SQUARE", image, Some((800, 800)), &good, 40., 40.),
        ("UNKNOWN", image, None, &good, 40., 40.),
        ("NOTHING", image, Some((0, 0)), &good, 40., 40.),
        ("STICKER", sticker, Some((512, 512)), &good, 44., 44.),
        ("BROKEN", image, Some((1600, 1000)), &broken, 60., 40.),
    ];
    let mut rows: Vec<Row> = cases
        .iter()
        .map(|(id, kind, size, bytes, ..)| {
            let mut row = row(quoting(own(id, "Yes"), "", *kind), (true, true));
            row.quote_image = Some(QuotePicture {
                image: RetainedImage::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    bytes.to_vec(),
                )),
                size: *size,
            });
            row
        })
        .collect();
    rows.push(row(quoting(own("NONE", "Yes"), "", image), (true, true)));
    let (mut cx, m) = draw(rows, cx);
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    for (id, .., width, height) in cases {
        let tile = bounds(&mut cx, "quote-tile", id);
        let line = bounds(&mut cx, "quote-summary", id);
        let picture = bounds(&mut cx, "quote-picture", id);
        near(picture.size.width, m.scaled(width));
        near(picture.size.height, m.scaled(height));
        near(tile.right() - picture.right(), m.space_md());
        assert!(picture.top() > tile.top() && picture.bottom() < tile.bottom());
        assert!(picture.left() - line.right() >= m.quote_picture_gap() - px(1.));
    }
    assert!(cx.debug_bounds("quote-picture-NONE").is_none());
}

const PAGE: &str = "https://harbourwalk.example/routes/2026/round?from=chat";

/// A message with a link whose larger picture is `size`.
fn linking(id: &str, text: &str, size: Option<(u32, u32)>) -> Row {
    let mut message = own(id, text);
    message.link_preview = velo_core::LinkPreview::new(PAGE, "The harbour walk", "Nine kilometres")
        .map(|preview| preview.with_picture(size.map(|_| stored(1)), size));
    let mut row = row(message, (true, true));
    row.link_picture = size.map(|_| LinkPicture::Loading);
    row
}

fn picture(width: u32, height: u32) -> RetainedImage {
    RetainedImage::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Jpeg,
        jpeg(width, height),
    ))
}

#[gpui::test]
fn a_link_has_its_picture_on_top_in_its_own_shape(cx: &mut gpui::TestAppContext) {
    let cases = [
        ("WIDE", (1200, 628), 340., 332. / 1.91),
        ("VIDEO", (1280, 720), 340., 332. * 9. / 16.),
        ("TALL", (720, 1280), 248., 300.),
    ];
    let mut rows: Vec<Row> = cases
        .iter()
        .map(|(id, size, ..)| {
            let mut row = linking(id, PAGE, Some(*size));
            row.message.link_preview.as_mut().unwrap().video = *id == "VIDEO";
            row
        })
        .collect();
    rows.push(linking("NONE", PAGE, None));
    let (mut cx, m) = draw(rows, cx);
    for (id, _, width, height) in cases {
        let bubble = bounds(&mut cx, "msg", id);
        let picture = bounds(&mut cx, "link-picture", id);
        let title = bounds(&mut cx, "link-title", id);
        let time = bounds(&mut cx, "time", id);
        near(bubble.size.width, m.scaled(width));
        near(picture.size.height, m.scaled(height));
        near(picture.left() - bubble.left(), m.media_inset());
        near(picture.top() - bubble.top(), m.media_inset());
        near(bubble.right() - picture.right(), m.media_inset());
        near(title.left() - bubble.left(), m.bubble_padding_x());
        near(title.top() - picture.bottom(), m.bubble_padding_y());
        near(bubble.right() - time.right(), m.bubble_padding_x());
    }
    let bubble = bounds(&mut cx, "msg", "NONE");
    let title = bounds(&mut cx, "link-title", "NONE");
    near(bubble.size.width, m.scaled(340.));
    near(title.top() - bubble.top(), m.bubble_padding_y());
    assert!(cx.debug_bounds("link-picture-NONE").is_none());
}

/// Nothing below a link moves when its picture comes, fails, or is known to
/// be on the way with only the tiny one here.
#[gpui::test]
fn a_link_is_as_large_before_its_picture_as_after(cx: &mut gpui::TestAppContext) {
    let states = [
        ("HERE", Some(LinkPicture::Here(picture(1200, 628))), None),
        ("LOADING", Some(LinkPicture::Loading), None),
        ("BLURRED", Some(LinkPicture::Loading), Some(picture(96, 50))),
        ("FAILED", Some(LinkPicture::Failed), None),
    ];
    let mut rows = Vec::new();
    for (id, state, tiny) in states.clone() {
        let mut row = linking(id, &format!("On Sunday? {PAGE}"), Some((1200, 628)));
        row.link_picture = state;
        row.card_image = tiny;
        rows.push(row);
    }
    // Known to be gone when the chat was opened: no place is kept for it.
    let mut gone = linking("GONE", PAGE, Some((1200, 628)));
    gone.link_picture = None;
    rows.push(gone);
    let (mut cx, _) = draw(rows, cx);
    let size = bounds(&mut cx, "msg", "HERE").size;
    for (id, ..) in states {
        assert_eq!(bounds(&mut cx, "msg", id).size, size, "{id}");
        assert!(bounds(&mut cx, "message-text-wrap", id).size.width > px(0.));
    }
    assert!(cx.debug_bounds("link-picture-GONE").is_none());
}

/// Enter on a message with a link opens its menu, which has the link's
/// actions.
#[gpui::test]
fn the_menu_of_a_link_opens_from_the_keyboard(cx: &mut gpui::TestAppContext) {
    let (mut cx, _) = draw(
        vec![
            row(own("PLAIN", "Ok"), (true, true)),
            linking("LINK", PAGE, None),
        ],
        cx,
    );
    let app = cx.update(|window, cx| {
        let root = window.root::<gpui_component::Root>().unwrap().unwrap();
        let rows = root.read(cx).view().clone().downcast::<Rows>().unwrap();
        rows.read(cx).app.clone()
    });
    // The window itself comes first.
    for stop in 0..3 {
        cx.update(|window, cx| {
            window.focus_next(cx);
            window.draw(cx).clear(cx);
        });
        cx.simulate_keystrokes("enter");
        let open = app.read_with(&cx, |app, _| app.message_menu_for().map(str::to_owned));
        match open.as_deref() {
            Some(id) => return assert_eq!(id, "LINK"),
            None => assert!(stop < 2, "no stop opens the menu"),
        }
    }
}
