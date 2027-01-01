//! Where the call card sits, and what it says once a call is over.
//!
//! The call itself lives in [`velo_core::CallState`], because the daemon
//! owns the session and hands a window the whole thing on attach. What stays
//! here is the part a second window must *not* inherit: this window's own
//! placement of the card. The card floats over the app rather than blocking
//! it, so its position outlives any single call — put it in a corner once and
//! it stays there.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Pixels, Point, Size, px};

/// A size that painting reports, for the next frame to read.
pub type Laid = Rc<Cell<Size<Pixels>>>;

/// A call that has just ended, said on the card for a moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallOver {
    pub call_id: String,
    pub peer_jid: String,
    pub peer_name: String,
    pub is_video: bool,
    pub how: HowOver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HowOver {
    /// People talked, for this many seconds.
    Talked(u32),
    NoAnswer,
    Declined,
    /// It never came to be, or broke before anybody was heard.
    Failed,
}

impl CallOver {
    /// Long enough to read, and to press one of the buttons where there are
    /// any.
    pub fn stays(&self) -> Duration {
        match self.how {
            HowOver::Talked(_) => Duration::from_millis(1600),
            _ => Duration::from_secs(8),
        }
    }
}

/// One window's presentation of whatever call is up.
#[derive(Debug, Clone, Default)]
pub struct CallCard {
    /// The card fills the window. Reset when the call ends.
    maximized: bool,
    /// The microphone and speaker choices are open.
    pub(crate) device_menu: bool,
    /// Somebody points at the line that says what is wrong.
    pub(crate) hint: bool,
    /// Our own picture is the large one and theirs is in the corner.
    pub(crate) swapped: bool,
    /// Where the card was dragged to, as an offset from its default corner.
    /// Kept across calls for the same reason.
    offset: Point<Pixels>,
    /// Pointer position at the last drag sample. Dragging is applied as a
    /// running delta rather than from a remembered start point, so a dropped
    /// or coalesced move event costs one frame of lag instead of snapping the
    /// card to the pointer.
    drag_anchor: Option<Point<Pixels>>,
    /// What the card actually laid out to, reported by the card itself as it
    /// is painted.
    ///
    /// Measured rather than assumed: the card is a different size ringing
    /// than connected and with a picture, and every one of those changes with
    /// the density and the base font. Bounding a drag by anything *but* the
    /// real size is how a card ends up half off the window on one side and
    /// short of the edge on the other.
    ///
    /// A shared cell because the reporter is a paint callback, which outlives
    /// any borrow of this struct.
    measured: Laid,
    /// The room it may be dragged in, reported the same way.
    room: Laid,
}

impl CallCard {
    pub fn is_maximized(&self) -> bool {
        self.maximized
    }

    pub fn toggle_maximized(&mut self) {
        self.maximized = !self.maximized;
        self.end_drag();
    }

    /// Where the card has been dragged to.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the drag is asserted about; the render reads the field"
        )
    )]
    pub fn offset(&self) -> Point<Pixels> {
        self.offset
    }

    /// The call went away.
    ///
    /// The next one starts small and with nothing open; the dragged position
    /// is deliberate and stays.
    pub fn call_ended(&mut self) {
        self.device_menu = false;
        self.hint = false;
        self.swapped = false;
        self.maximized = false;
        self.drag_anchor = None;
    }

    pub fn drag_by(&mut self, delta: Point<Pixels>) {
        self.offset.x += delta.x;
        self.offset.y += delta.y;
    }

    /// The pointer went down on the card.
    pub fn begin_drag(&mut self, at: Point<Pixels>) {
        if !self.is_maximized() {
            self.drag_anchor = Some(at);
        }
    }

    /// The pointer moved while dragging. Returns whether the card moved.
    pub fn drag_to(&mut self, at: Point<Pixels>) -> bool {
        let Some(anchor) = self.drag_anchor else {
            return false;
        };
        if at == anchor {
            return false;
        }
        self.drag_by(Point {
            x: at.x - anchor.x,
            y: at.y - anchor.y,
        });
        self.drag_anchor = Some(at);
        true
    }

    pub fn end_drag(&mut self) {
        self.drag_anchor = None;
    }

    pub fn is_dragging(&self) -> bool {
        self.drag_anchor.is_some()
    }

    /// Where the card should report what it laid out to, and in what room.
    pub fn measurements(&self) -> (Laid, Laid) {
        (Rc::clone(&self.measured), Rc::clone(&self.room))
    }

    pub fn room(&self) -> Size<Pixels> {
        self.room.get()
    }

    /// Whether the card rests `top` below the window's edge in the lower half
    /// of the window, where a list has more room above it.
    pub fn lies_low(&self, top: Pixels) -> bool {
        let middle = top + self.offset.y + self.measured.get().height * 0.5;
        middle > self.room.get().height * 0.5 && self.offset.y > px(0.0)
    }

    /// How much of the corner it starts in is taken by it.
    pub fn takes_of_the_corner(&self) -> Pixels {
        let card = self.measured.get();
        if self.maximized || -self.offset.x > card.width || self.offset.y > card.height {
            px(0.0)
        } else {
            self.offset.y + card.height
        }
    }

    /// How far the card may travel from its corner, in this window.
    ///
    /// The card is pinned to the top-right and offset from there, so the
    /// travel available is the window minus the card itself minus what it
    /// keeps free on either side: `inset`, and `top` above it. Zero until the card has been painted once,
    /// which is correct: nothing can be dragged before it exists.
    fn travel(&self, top: Pixels, inset: Pixels) -> Point<Pixels> {
        let (card, room) = (self.measured.get(), self.room.get());
        // The doc comment above is the invariant, and it has to be enforced
        // rather than assumed: an unmeasured card is zero by zero, and
        // subtracting that from the window says the card may travel the whole
        // of it — which is how a drag before the first paint sent it off the
        // far edge.
        if card.width <= px(0.0) || card.height <= px(0.0) {
            return Point::default();
        }
        Point {
            x: (room.width - card.width - inset - inset).max(px(0.0)),
            y: (room.height - card.height - top - inset).max(px(0.0)),
        }
    }

    /// Keep the card inside the window.
    ///
    /// Applied on every drag sample *and* on every frame: a window resized
    /// smaller than the offset the card was dragged to would otherwise leave
    /// it — and its hang-up control — off screen.
    pub fn clamp_to(&mut self, top: Pixels, inset: Pixels) {
        let travel = self.travel(top, inset);
        // Left and down from the top-right corner, so x is negative travel
        // and y is positive.
        self.offset.x = self.offset.x.clamp(-travel.x, px(0.0));
        self.offset.y = self.offset.y.clamp(px(0.0), travel.y);
    }

    /// The offset to draw at, clamped without disturbing the stored one.
    ///
    /// A window that shrinks and grows again should put the card back where
    /// it was rather than leaving it where the smaller window forced it.
    pub fn drawn_offset(&self, top: Pixels, inset: Pixels) -> Point<Pixels> {
        let travel = self.travel(top, inset);
        Point {
            x: self.offset.x.clamp(-travel.x, px(0.0)),
            y: self.offset.y.clamp(px(0.0), travel.y),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximizing_restores_the_dragged_position() {
        let mut card = measured_card();
        card.drag_by(Point {
            x: px(-40.0),
            y: px(60.0),
        });
        let offset = card.offset();
        card.begin_drag(Point::default());
        card.toggle_maximized();
        assert!(card.is_maximized());
        assert!(!card.is_dragging());
        card.begin_drag(Point::default());
        assert!(!card.is_dragging());
        card.toggle_maximized();
        assert_eq!(card.offset(), offset);
        card.toggle_maximized();
        card.call_ended();
        assert!(!card.is_maximized());
        assert_eq!(card.offset(), offset);
    }

    #[test]
    fn the_dragged_position_outlives_the_call() {
        let mut card = measured_card();
        card.drag_by(Point {
            x: px(-40.0),
            y: px(60.0),
        });
        card.call_ended();
        assert_eq!(card.offset().x, px(-40.0));
        assert_eq!(card.offset().y, px(60.0));
    }

    /// The card is 340x400 in a 1000x700 window with a 20px inset, so it may
    /// travel 1000-340-40 = 620 left and 700-400-40 = 260 down.
    fn measured_card() -> CallCard {
        let card = CallCard::default();
        card.measured.set(Size {
            width: px(340.0),
            height: px(400.0),
        });
        card.room.set(window());
        card
    }

    fn window() -> Size<Pixels> {
        Size {
            width: px(1000.0),
            height: px(700.0),
        }
    }

    #[test]
    fn a_card_may_travel_the_window_less_its_own_size() {
        let mut card = measured_card();
        card.drag_by(Point {
            x: px(-9000.0),
            y: px(9000.0),
        });
        card.clamp_to(px(20.0), px(20.0));
        assert_eq!(
            card.offset().x,
            px(-620.0),
            "its left edge stops at the inset"
        );
        assert_eq!(card.offset().y, px(260.0), "so does its bottom edge");
    }

    #[test]
    fn a_card_cannot_be_pushed_past_the_corner_it_starts_in() {
        let mut card = measured_card();
        card.drag_by(Point {
            x: px(200.0),
            y: px(-200.0),
        });
        card.clamp_to(px(20.0), px(20.0));
        assert_eq!(card.offset(), Point::default());
    }

    /// A window that shrinks and grows again should put the card back rather
    /// than leaving it where the smaller window forced it.
    #[test]
    fn a_shrinking_window_does_not_consume_the_dragged_position() {
        let mut card = measured_card();
        card.drag_by(Point {
            x: px(-600.0),
            y: px(0.0),
        });
        let cramped = Size {
            width: px(500.0),
            height: px(700.0),
        };
        card.room.set(cramped);
        assert_eq!(
            card.drawn_offset(px(20.0), px(20.0)).x,
            px(-120.0),
            "drawn where it fits"
        );
        assert_eq!(card.offset().x, px(-600.0), "remembered where it was put");
        card.room.set(window());
        assert_eq!(card.drawn_offset(px(20.0), px(20.0)).x, px(-600.0));
    }

    /// Below the bar of the conversation, which stays in reach.
    #[test]
    fn a_card_that_starts_lower_has_less_way_down() {
        let mut card = measured_card();
        card.drag_by(Point {
            x: px(0.0),
            y: px(9000.0),
        });
        card.clamp_to(px(90.0), px(20.0));
        assert_eq!(card.offset().y, px(190.0));
        assert!(card.lies_low(px(90.0)));
        assert!(!measured_card().lies_low(px(90.0)));
    }

    /// Other cards of the same corner go below it, unless it was moved away.
    #[test]
    fn the_corner_is_free_once_the_card_is_elsewhere() {
        let mut card = measured_card();
        assert_eq!(card.takes_of_the_corner(), px(400.0));
        card.drag_by(Point {
            x: px(-350.0),
            y: px(0.0),
        });
        assert_eq!(card.takes_of_the_corner(), px(0.0));
    }

    #[test]
    fn an_unmeasured_card_does_not_move() {
        let mut card = CallCard::default();
        card.drag_by(Point {
            x: px(-100.0),
            y: px(100.0),
        });
        card.clamp_to(px(20.0), px(20.0));
        assert_eq!(
            card.offset(),
            Point::default(),
            "nothing can be dragged before it has been drawn"
        );
    }

    #[test]
    fn a_drag_without_a_press_moves_nothing() {
        let mut card = CallCard::default();
        assert!(!card.drag_to(Point {
            x: px(10.0),
            y: px(10.0)
        }));
        assert_eq!(card.offset(), Point::default());
    }
}
