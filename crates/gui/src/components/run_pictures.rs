//! The sender's picture beside a run of messages in a group.
//!
//! A run has one picture. It rests beside the foot of the last message, stays
//! above the message box while that one is still further down, and never goes
//! above the first. No row can draw that, so the rows only keep room for it
//! and [`layer`] draws the pictures over them.
//!
//! The list paints the rows it holds again without laying them out, so what a
//! row measured is kept, counted from its own corner, and the list says where
//! each row is in this frame.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Entity, InteractiveElement as _, IntoElement,
    ListState, ParentElement as _, Pixels, SharedString, Styled as _, canvas, div, point, px,
};
use velo_core::ChatMessage;

use crate::app::{BubbleIds, MessageListCache, TimelineItem, WhatsAppApp};
use crate::components::Avatar;
use crate::theme::Metrics;

/// Rows remembered from earlier chats before they are forgotten.
const KEPT_ROWS: usize = 4096;

/// What the rows of a group measured, by their element ids.
#[derive(Clone, Default)]
pub(crate) struct RunPictures(Rc<RefCell<Measured>>);

#[derive(Default)]
struct Measured {
    chat: SharedString,
    rows: HashMap<SharedString, Room>,
}

/// The room a row keeps for the picture, from the row's top left corner. It
/// is as tall as what the row shows.
#[derive(Clone, Copy)]
struct Room {
    left: Pixels,
    top: Pixels,
    bottom: Pixels,
}

/// Where one row notes the room it keeps.
#[derive(Clone)]
pub struct PicturePlace {
    room: Rc<Cell<Option<Bounds<Pixels>>>>,
    row: SharedString,
    pictures: RunPictures,
}

impl PicturePlace {
    /// Goes into the row after its content, over the whole of it.
    pub(crate) fn measured(self) -> impl IntoElement {
        canvas(
            move |row, _, _| {
                if let Some(room) = self.room.get() {
                    let room = Room {
                        left: if gpui::right_to_left() {
                            row.right() - room.right()
                        } else {
                            room.left() - row.left()
                        },
                        top: room.top() - row.top(),
                        bottom: room.bottom() - row.top(),
                    };
                    self.pictures.0.borrow_mut().rows.insert(self.row, room);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

/// The room beside a bubble, which `place` is told about.
pub(crate) fn picture_room(place: Option<PicturePlace>, metrics: Metrics) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .self_stretch()
        .w(metrics.avatar_inline())
        .min_h(metrics.avatar_inline())
        .children(place.map(|place| {
            canvas(
                move |bounds, _, _| place.room.set(Some(bounds)),
                |_, _, _, _| {},
            )
            .size_full()
        }))
}

/// The place of the picture in row `ix`, if it is a message of somebody else.
pub(crate) fn place_in(
    ix: usize,
    items: &[TimelineItem],
    messages: &[Arc<ChatMessage>],
    ids: &[BubbleIds],
    chat: &SharedString,
    app: &Entity<WhatsAppApp>,
    cx: &App,
) -> Option<PicturePlace> {
    let Some(TimelineItem::Message { ix, .. }) = items.get(ix) else {
        return None;
    };
    messages.get(*ix).filter(|message| is_received(message))?;
    let pictures = app.read(cx).run_pictures.clone();
    {
        let mut measured = pictures.0.borrow_mut();
        if measured.chat != *chat {
            measured.chat = chat.clone();
            if measured.rows.len() > KEPT_ROWS {
                measured.rows.clear();
            }
        }
    }
    Some(PicturePlace {
        room: Rc::default(),
        row: ids.get(*ix)?.row.clone(),
        pictures,
    })
}

fn is_received(message: &ChatMessage) -> bool {
    !message.is_from_me && message.system.is_none()
}

/// Whether the message has its sender's picture beside it. A voice note has it
/// in the bubble.
fn has_picture_beside(message: &ChatMessage) -> bool {
    !message
        .media
        .as_ref()
        .is_some_and(|media| media.is_voice_note)
        || crate::labs::hidden_by_delete(message)
}

/// The rows of one run that are on screen, and what is known of the rest.
#[derive(Debug, PartialEq)]
struct Run {
    /// The first and the last row on screen.
    rows: (usize, usize),
    /// The first message with the picture beside it, unless it is above.
    first: Option<usize>,
    /// The last one, unless it is below.
    last: Option<usize>,
}

/// The runs with a picture among the rows `shown`.
///
/// Looks past them only until the next message with a picture beside it, so a
/// run may be of any length.
fn runs_on_screen(
    items: &[TimelineItem],
    messages: &[Arc<ChatMessage>],
    shown: std::ops::Range<usize>,
) -> Vec<Run> {
    let message = |row: usize| match items.get(row) {
        Some(TimelineItem::Message { ix, starts_run, .. }) => {
            messages.get(*ix).map(|message| (message, *starts_run))
        }
        _ => None,
    };
    let goes_on = |row: usize| message(row).is_some_and(|(_, starts)| !starts);
    let beside = |row: usize| message(row).is_some_and(|(message, _)| has_picture_beside(message));

    let mut runs = Vec::new();
    let mut row = shown.start;
    while row < shown.end {
        let top = row;
        row += 1;
        let Some((first, _)) = message(top) else {
            continue;
        };
        while row < shown.end && goes_on(row) {
            row += 1;
        }
        if !is_received(first) {
            continue;
        }
        let mut above = top;
        let more_above = loop {
            if !goes_on(above) || above == 0 {
                break false;
            }
            above -= 1;
            if beside(above) {
                break true;
            }
        };
        let more_below = (row..items.len())
            .take_while(|row| goes_on(*row))
            .any(beside);
        let first = (top..row).find(|row| beside(*row));
        let last = (top..row).rev().find(|row| beside(*row));
        // All of them are above, or all of them below.
        if first.is_none() && !(more_above && more_below) {
            continue;
        }
        runs.push(Run {
            rows: (top, row - 1),
            first: first.filter(|_| !more_above),
            last: last.filter(|_| !more_below),
        });
    }
    runs
}

/// The top of a picture of this `size`: beside the foot of the last message,
/// `line` at the lowest, and not above the `first` message.
fn picture_top(
    size: Pixels,
    line: Pixels,
    first_top: Option<Pixels>,
    last_bottom: Option<Pixels>,
) -> Pixels {
    let mut top = line - size;
    if let Some(first) = first_top {
        top = top.max(first);
    }
    if let Some(last) = last_bottom {
        top = top.min(last - size);
    }
    top
}

/// The pictures over the rows of `list`, for a place beside it that lays
/// itself out after it. `foot` is how much of the list's foot has no rows when
/// it rests at its end.
pub(crate) fn layer(
    cache: &MessageListCache,
    list: ListState,
    app: Entity<WhatsAppApp>,
    foot: Pixels,
    size: Pixels,
) -> impl IntoElement + use<> {
    let items = Arc::clone(&cache.items);
    let messages = Arc::clone(&cache.messages);
    let ids = Arc::clone(&cache.ids);
    canvas(
        move |_, window, cx| {
            let placed = list.placed_items();
            let (Some((from, _)), Some((to, _))) = (placed.first(), placed.last()) else {
                return Vec::new();
            };
            let from = *from;
            // Rows stand on whole pixels of the screen, and so does this.
            let scale = window.scale_factor();
            let line =
                px((f32::from(list.viewport_bounds().bottom() - foot) * scale).round() / scale);
            let pictures = app.read(cx).run_pictures.clone();
            let measured = pictures.0.borrow();
            let message_of = |row: usize| match items.get(row) {
                Some(TimelineItem::Message { ix, .. }) => Some(*ix),
                _ => None,
            };
            let room = |row: usize| {
                let (_, bounds) = placed.get(row - from)?;
                let room = measured.rows.get(&ids.get(message_of(row)?)?.row)?;
                Some((bounds.origin, *room))
            };

            let mut drawn: Vec<AnyElement> = Vec::new();
            for run in runs_on_screen(&items, &messages, from..*to + 1) {
                // The person goes on writing in the next row, which has the
                // picture while it is on screen.
                if run.rows.1 < *to
                    && matches!(
                        items.get(run.rows.1),
                        Some(TimelineItem::Message {
                            ends_run: false,
                            ..
                        })
                    )
                {
                    continue;
                }
                // An arriving message slides in. The ones before it do not, so
                // the topmost says how far from the edge the picture stands.
                let Some((corner, at)) = room(run.rows.0) else {
                    continue;
                };
                let top = picture_top(
                    size,
                    line,
                    run.first
                        .and_then(room)
                        .map(|(corner, room)| corner.y + room.top),
                    run.last
                        .and_then(room)
                        .map(|(corner, room)| corner.y + room.bottom),
                );
                let Some(message) = message_of(run.rows.0).and_then(|ix| messages.get(ix)) else {
                    continue;
                };
                // One person can write from several addresses.
                let key = (run.rows.0..=run.rows.1).find_map(|row| {
                    let message = messages.get(message_of(row)?)?;
                    app.read(cx).person_picture(&message.sender)
                });
                let place = drawn.len();
                let selector = key.clone().unwrap_or_else(|| "none".into());
                let mut picture = div()
                    .debug_selector(move || format!("run-picture-{place}"))
                    .child(
                        div()
                            .debug_selector(move || format!("run-picture-of-{selector}"))
                            .child(
                                Avatar::new(
                                    message.sender.clone(),
                                    message.author_label().as_ref(),
                                    size,
                                )
                                .picture(key, None),
                            ),
                    )
                    .into_any_element();
                picture.prepaint_as_root(
                    point(corner.x + at.left, top),
                    gpui::size(size, size).map(AvailableSpace::Definite),
                    window,
                    cx,
                );
                drawn.push(picture);
            }
            drawn
        },
        |_, pictures, window, cx| {
            for mut picture in pictures {
                picture.paint(window, cx);
            }
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_rests_follows_and_stops() {
        let top = |first: Option<f32>, last: Option<f32>| {
            f32::from(picture_top(px(30.), px(500.), first.map(px), last.map(px)))
        };
        // Beside the foot of the last message.
        assert_eq!(top(Some(100.), Some(400.)), 370.);
        assert_eq!(top(None, Some(20.)), -10.);
        // Above the message box while the last message is further down.
        assert_eq!(top(Some(100.), Some(900.)), 470.);
        assert_eq!(top(None, None), 470.);
        // Not above the first message, with which it leaves.
        assert_eq!(top(Some(480.), None), 480.);
        assert_eq!(top(Some(490.), Some(520.)), 490.);
    }

    /// Runs written as letters: `a` and `b` are people, a capital is a voice
    /// note, `m` is ours and `-` a day.
    fn runs(rows: &str, shown: std::ops::Range<usize>) -> Vec<Run> {
        let mut messages = Vec::new();
        let mut items = Vec::new();
        let mut before = '-';
        for letter in rows.chars() {
            let who = letter.to_ascii_lowercase();
            if letter == '-' {
                items.push(TimelineItem::Encryption);
            } else {
                let mut message = if who == 'm' {
                    velo_core::fixtures::outgoing("id", "text")
                } else {
                    velo_core::fixtures::message("id", &who.to_string(), "text")
                };
                if letter.is_uppercase() {
                    let mut voice = velo_core::fixtures::media(velo_core::MediaType::Audio);
                    voice.is_voice_note = true;
                    message.media = Some(voice);
                }
                items.push(TimelineItem::Message {
                    ix: messages.len(),
                    starts_run: before != who,
                    ends_run: false,
                    album: Arc::default(),
                    meets_above: false,
                    meets_below: false,
                });
                messages.push(Arc::new(message));
            }
            before = who;
        }
        runs_on_screen(&items, &messages, shown)
    }

    fn run(rows: (usize, usize), first: Option<usize>, last: Option<usize>) -> Run {
        Run { rows, first, last }
    }

    #[test]
    fn each_run_on_screen_has_one_picture() {
        assert_eq!(
            runs("-aaabbm-b", 0..9),
            [
                run((1, 3), Some(1), Some(3)),
                run((4, 5), Some(4), Some(5)),
                run((8, 8), Some(8), Some(8)),
            ]
        );
        // Its ends are out of view.
        assert_eq!(runs("aaaaaa", 2..4), [run((2, 3), None, None)]);
        assert_eq!(runs("aaab", 1..4)[0], run((1, 2), None, Some(2)));
        assert_eq!(runs("baaa", 0..2)[1], run((1, 1), Some(1), None));
    }

    #[test]
    fn a_picture_belongs_to_what_is_not_a_voice_note() {
        assert_eq!(runs("AaAaA", 0..5), [run((0, 4), Some(1), Some(3))]);
        assert_eq!(runs("AAA", 0..3), []);
        // Between two others it goes past them.
        assert_eq!(runs("aAAa", 1..3), [run((1, 2), None, None)]);
        // The others are all above, or all below.
        assert_eq!(runs("aAAA", 2..4), []);
        assert_eq!(runs("AAaa", 0..2), []);
        // Only voice notes are left out of view.
        assert_eq!(runs("AaA", 1..2), [run((1, 1), Some(1), Some(1))]);
    }
}
