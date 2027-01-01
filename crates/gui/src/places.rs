//! The places the side rail leads to, and the way from one to another.
//!
//! They lie one under the other in the rail's order, and the window looks at
//! one of them. Going to a lower one moves everything beside the rail up and
//! out while the new place follows from below; going to a higher one is the
//! other way round. With the rail at the foot of a phone it is sideways.
//!
//! The new place is built once, where it comes to rest, and takes clicks and
//! typing from its first frame. What leaves is what the last frame showed of
//! it, so neither is built again on the way: see [`gpui::Glide`]. The frames
//! in between are asked for by [`PlaceTicker`] alone, which is drawn beside
//! the window's body and not in it: a view notified inside a cached one has
//! that one built again.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Element, ElementId, Entity, Glide, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Size, Style, WeakEntity, Window, canvas, div, fill,
    point, px, relative, size,
};
use wacore::time::Instant;

use crate::app::{Destination, WhatsAppApp};
use crate::motion;

/// One of the rail's items that something else is shown for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    In(Destination),
    Calls,
    Files,
    Labs,
    Settings,
}

impl Place {
    const COUNT: usize = Destination::ALL.len() + 4;

    /// Where it stands in the rail, counted from the top. Whatever else the
    /// rail leads to one day, accounts for one, only needs its number here.
    pub(crate) fn rank(self) -> usize {
        let after = Destination::ALL.len();
        match self {
            Self::In(destination) => Destination::ALL
                .iter()
                .position(|other| *other == destination)
                .unwrap_or(0),
            Self::Calls => after,
            Self::Files => after + 1,
            Self::Labs => after + 2,
            Self::Settings => after + 3,
        }
    }

    /// Both are the Settings screen, which has its own way between them.
    fn is_settings(self) -> bool {
        matches!(self, Self::Labs | Self::Settings)
    }
}

/// From one place to its neighbour, and for each place further.
const NEXT_DOOR: Duration = Duration::from_millis(350);
const FURTHER: Duration = Duration::from_millis(20);
/// The longest way takes no longer, whatever the Motion setting.
const LONGEST: Duration = Duration::from_millis(450);

/// The curve of the way: slow, fast, slow. `slope` is how fast it starts, in
/// ways per span, for one that takes over from another.
fn ease(slope: f32, part: f32) -> f32 {
    if part <= 0. || part >= 1. {
        return part.clamp(0., 1.);
    }
    let x1 = if slope > 2.5 { 1. / slope } else { 0.4 };
    let (y1, x2, y2) = ((x1 * slope).min(1.), 0.2, 1.);
    let on = |a: f32, b: f32, s: f32| {
        let r = 1. - s;
        3. * r * r * s * a + 3. * r * s * s * b + s * s * s
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..20 {
        let middle = (low + high) / 2.;
        if on(x1, x2, middle) < part {
            low = middle;
        } else {
            high = middle;
        }
    }
    on(y1, y2, (low + high) / 2.)
}

/// A way under way. Distances are in lengths of the area the places are in;
/// positive is below, or to the right.
#[derive(Clone, Copy, Debug)]
struct Way {
    began: Instant,
    span: Duration,
    /// Where the new place set out from.
    from: f32,
    slope: f32,
    /// Where the old place is, seen from the new one.
    beside: f32,
    /// How far from its resting place it was when its still was taken.
    taken_at: f32,
    /// Whether that still is one place, and not two on their way.
    single: bool,
}

impl Way {
    fn part(&self, now: Instant) -> f32 {
        let gone = now.saturating_duration_since(self.began);
        (gone.as_secs_f32() / self.span.as_secs_f32()).min(1.)
    }

    fn arrived(&self, now: Instant) -> bool {
        self.part(now) >= 1.
    }

    /// Where the new place is.
    fn at(&self, now: Instant) -> f32 {
        self.from * (1. - ease(self.slope, self.part(now)))
    }

    /// How fast it moves, in lengths a second.
    fn speed(&self, now: Instant) -> f32 {
        let part = self.part(now);
        let (before, after) = ((part - 0.01).max(0.), (part + 0.01).min(1.));
        let gone = ease(self.slope, before) - ease(self.slope, after);
        self.from * gone / ((after - before) * self.span.as_secs_f32())
    }

    /// The way from the place `old` to `new`, `under_way` what is not done of
    /// the one before with where it was drawn last, and `back` whether that
    /// one came from `new`.
    fn between(
        old: Place,
        new: Place,
        under_way: Option<(&Way, f32)>,
        back: bool,
        now: Instant,
    ) -> Self {
        let steps = new.rank().abs_diff(old.rank()).max(1) as u32;
        let whole = motion::duration(NEXT_DOOR + FURTHER * (steps - 1)).min(LONGEST);
        let direction = if new.rank() > old.rank() { 1. } else { -1. };
        let mut way = Self {
            began: now,
            span: whole,
            from: direction,
            slope: 0.,
            beside: -direction,
            taken_at: 0.,
            single: under_way.is_none(),
        };
        let Some((before, drawn)) = under_way else {
            return way;
        };
        if back && before.single {
            // Turn round: both are still there, each where it is.
            way.from = drawn + before.beside;
            way.beside = -before.beside;
            way.taken_at = drawn;
            way.single = true;
            way.span = whole.mul_f32(way.from.abs().clamp(0.5, 1.));
        }
        let speed = before.speed(now);
        if speed * way.from < 0. {
            way.slope = (speed * way.span.as_secs_f32() / way.from).abs();
        }
        way
    }
}

/// Where the rail's mark comes from: places, and how much of each.
type Trail = Vec<(Place, f32)>;

/// The trail of a mark that got `gone` of its way to `to`.
fn trail_on(trail: &Trail, to: Place, gone: f32) -> Trail {
    let mut on: Trail = Vec::new();
    let parts = trail
        .iter()
        .map(|(place, part)| (*place, part * (1. - gone)));
    for (place, part) in parts.chain([(to, gone)]) {
        match on.iter_mut().find(|(other, _)| *other == place) {
            Some((_, sum)) => *sum += part,
            None => on.push((place, part)),
        }
    }
    on
}

/// Which place is shown and how it gets there. Shared by the window's body,
/// the rail and the ticker without being an entity: the body must not depend
/// on something that changes with every frame.
#[derive(Clone, Default)]
pub(crate) struct PlaceMotion(Rc<RefCell<Motion>>);

#[derive(Default)]
struct Motion {
    glide: Glide,
    place: Option<Place>,
    left: Option<Place>,
    way: Option<Way>,
    /// Where the last frame had the new place.
    drawn: f32,
    trail: Trail,
    sideways: bool,
    /// The area the places are in, and the rail's items, as last laid out.
    area: Size<Pixels>,
    items: [Option<Bounds<Pixels>>; Place::COUNT],
    picked: bool,
    /// Whether the window has been asked for the frame without the way.
    ended: bool,
    /// Counts up whenever the ticker must be drawn anew at once.
    turn: usize,
    #[cfg(test)]
    ahead: Duration,
}

impl Motion {
    fn now(&self) -> Instant {
        // A test says itself how much time has passed, but not a window that
        // is only opened to be looked at.
        #[cfg(test)]
        if std::env::var_os("VELO_VISUAL_REVIEW").is_none() {
            return tests::start() + self.ahead;
        }
        Instant::now()
    }

    fn stop(&mut self) {
        self.turn += 1;
        self.way = None;
        self.drawn = 0.;
        self.trail.clear();
        self.glide.rest();
    }

    fn pose(&mut self, now: Instant, window: &Window) {
        let Some(way) = self.way else {
            return;
        };
        if way.arrived(now) {
            self.drawn = 0.;
            self.glide.rest();
            return;
        }
        self.drawn = way.at(now);
        let along = |lengths: f32| {
            if self.sideways {
                // The rail's next place is to the left of one from right to left.
                let lengths = if gpui::right_to_left() {
                    -lengths
                } else {
                    lengths
                };
                point(self.area.width * lengths, px(0.))
            } else {
                point(px(0.), self.area.height * lengths)
            }
        };
        let old = self.drawn + way.beside - way.taken_at;
        self.glide.set(along(self.drawn), along(old), window);
    }

    /// Set out from `old` to `new`. `None` if the last frame did not have
    /// the old place, and there is nothing to move.
    fn set_out(&mut self, old: Place, new: Place, now: Instant, window: &Window) -> Option<()> {
        let back = self.left == Some(new);
        let under_way = self.way.as_ref().map(|way| (way, self.drawn));
        let way = Way::between(old, new, under_way, back, now);
        // Turning round, the new place is drawn again itself.
        let whole = way.taken_at == 0.;
        let still = window.still_of(&self.glide, whole)?;
        let gone = self
            .way
            .as_ref()
            .map_or(1., |way| 1. - self.drawn / way.from);
        self.trail = trail_on(&self.trail, old, gone);
        self.left = Some(old);
        self.way = Some(way);
        self.ended = false;
        self.turn += 1;
        self.glide.leave(still);
        self.pose(now, window);
        Some(())
    }

    fn mark(&self, now: Instant) -> Option<Bounds<Pixels>> {
        let (place, way) = (self.place?, self.way.as_ref()?);
        let gone = 1. - way.at(now) / way.from;
        let mut mark = Bounds::<Pixels>::default();
        for (place, part) in trail_on(&self.trail, place, gone) {
            let item = self.items[place.rank()]?;
            mark.origin += item.origin * part;
            mark.size.width += item.size.width * part;
            mark.size.height += item.size.height * part;
        }
        Some(mark)
    }
}

impl PlaceMotion {
    /// The next place is chosen in the rail, not from within a place.
    pub(crate) fn pick(&self) {
        self.0.borrow_mut().picked = true;
    }

    /// Whether the way to the place shown is not over.
    pub(crate) fn is_moving(&self) -> bool {
        self.0.borrow().way.is_some()
    }

    /// `place` is about to be drawn. Called before the body and the ticker
    /// are, every time. Returns whether it was picked in the rail with the
    /// pointer and is another than before.
    pub(crate) fn arrive(&self, place: Place, sideways: bool, window: &Window, cx: &App) -> bool {
        let mut motion = self.0.borrow_mut();
        let now = motion.now();
        let picked = std::mem::take(&mut motion.picked);
        if motion.way.is_some_and(|way| way.arrived(now)) {
            motion.stop();
        }
        let Some(old) = motion.place.replace(place).filter(|old| *old != place) else {
            return false;
        };
        motion::arrive_at_place();
        let by_keyboard = window.last_input_was_keyboard();
        let within = old.is_settings() && place.is_settings() && !picked;
        let at_once = within
            || by_keyboard
            || cx.reduce_motion()
            || !motion::continuous(motion::level())
            || motion.sideways != sideways;
        motion.sideways = sideways;
        if at_once || motion.set_out(old, place, now, window).is_none() {
            motion.stop();
        }
        picked && !by_keyboard
    }

    /// What stands beside the rail, `content` a flex item that fills it.
    pub(crate) fn stage(&self, content: impl IntoElement) -> AnyElement {
        // Those on screen put themselves in again.
        self.0.borrow_mut().items = Default::default();
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(Stage {
                motion: self.clone(),
                content: content.into_any_element(),
            })
            .into_any_element()
    }

    /// Lies over the rail's item for `place` and keeps where that is.
    pub(crate) fn item(&self, place: Place) -> impl IntoElement + use<> {
        let motion = self.clone();
        canvas(
            move |bounds, window, _| {
                // As much of it as the rail shows in a low window.
                let seen = bounds.intersect(&window.content_mask().bounds);
                motion.0.borrow_mut().items[place.rank()] = Some(seen);
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }

    #[cfg(test)]
    pub(crate) fn pass(&self, time: Duration) {
        self.0.borrow_mut().ahead += time;
    }

    #[cfg(test)]
    pub(crate) fn position(&self) -> f32 {
        self.0.borrow().drawn
    }

    #[cfg(test)]
    pub(crate) fn holds_still(&self) -> bool {
        self.0.borrow().glide.has_still()
    }
}

/// Moves the places on, a frame at a time, and draws the rail's mark on its
/// way, over the rail. The only view that is drawn again while they move.
pub(crate) struct PlaceTicker {
    motion: PlaceMotion,
    app: WeakEntity<WhatsAppApp>,
}

impl PlaceTicker {
    pub(crate) fn new(
        motion: PlaceMotion,
        app: WeakEntity<WhatsAppApp>,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|_| Self { motion, app })
    }

    /// The ticker, over the whole window. Not the one of the last frame if a
    /// way has begun or is over since.
    pub(crate) fn over_window(
        motion: &PlaceMotion,
        ticker: Entity<Self>,
    ) -> impl IntoElement + use<> {
        let turn = motion.0.borrow().turn;
        div()
            .id(("place-ticker", turn))
            .absolute()
            .inset_0()
            .child(ticker)
    }
}

impl Render for PlaceTicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut motion = self.motion.0.borrow_mut();
        let now = motion.now();
        motion.pose(now, window);
        if let Some(way) = motion.way {
            if !way.arrived(now) {
                let ticker = cx.entity_id();
                window.on_next_frame(move |_, cx| cx.notify(ticker));
            } else if !std::mem::replace(&mut motion.ended, true) {
                // The rail draws its mark itself again from here on.
                let app = self.app.clone();
                window.on_next_frame(move |_, cx| {
                    let _ = app.update(cx, |_, cx| cx.notify());
                });
            }
        }
        let shared = self.motion.clone();
        let color = crate::theme::material::rail_selected(cx);
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                let motion = shared.0.borrow();
                if let Some(mark) = motion.mark(now) {
                    let radius = mark.size.width.min(mark.size.height) / 2.;
                    window.paint_quad(fill(mark, color).corner_radii(radius));
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

/// Paints a place where [`Motion`] has it.
struct Stage {
    motion: PlaceMotion,
    content: AnyElement,
}

impl Element for Stage {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let content = self.content.request_layout(window, cx);
        let style = Style {
            display: gpui::Display::Flex,
            size: size(relative(1.).into(), relative(1.).into()),
            ..Default::default()
        };
        (window.request_layout(style, [content], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.motion.0.borrow_mut().area = bounds.size;
        self.content.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let glide = self.motion.0.borrow().glide.clone();
        window.paint_glide(&glide, bounds, |window| self.content.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    // Named, not `super::*`: the glob brings gpui's own `test` macro along,
    // which shadows the standard one.
    use super::{Duration, Instant, LONGEST, NEXT_DOOR, Place, Way, ease, trail_on};
    use crate::app::Destination;

    pub(super) fn start() -> Instant {
        thread_local! {
            static START: Instant = Instant::now();
        }
        START.with(|start| *start)
    }

    const ALL: [Place; Place::COUNT] = [
        Place::In(Destination::Chats),
        Place::In(Destination::Status),
        Place::In(Destination::Channels),
        Place::In(Destination::Communities),
        Place::Calls,
        Place::Files,
        Place::Labs,
        Place::Settings,
    ];

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.02, "{a} is not {b}");
    }

    #[test]
    fn a_lower_place_comes_from_below_and_a_higher_one_from_above() {
        let now = Instant::now();
        for (at, old) in ALL.into_iter().enumerate() {
            assert_eq!(old.rank(), at);
            for new in ALL {
                if new == old {
                    continue;
                }
                let way = Way::between(old, new, None, false, now);
                let below = new.rank() > old.rank();
                assert_eq!(way.at(now), if below { 1. } else { -1. });
                assert_eq!(way.beside, -way.from);
                assert!(way.span >= NEXT_DOOR && way.span <= LONGEST);
                assert_eq!(way.at(now + way.span), 0.);
                assert!(way.arrived(now + way.span));
                if old.rank().abs_diff(new.rank()) == 1 {
                    assert_eq!(way.span, NEXT_DOOR);
                }
            }
        }
    }

    #[test]
    fn the_curve_only_goes_forward_and_can_start_at_speed() {
        near(ease(0., 0.4), 0.61);
        for slope in [0., 1., 2.7, 6.] {
            let mut last = 0.;
            for step in 0..=100 {
                let gone = ease(slope, step as f32 / 100.);
                assert!(gone >= last - 0.001 && gone <= 1.001);
                last = gone;
            }
            near((ease(slope, 0.02) / 0.02 - slope) / 10., 0.);
        }
    }

    #[test]
    fn going_on_does_not_jump_or_stop() {
        let now = Instant::now();
        let first = Way::between(ALL[0], ALL[1], None, false, now);
        let turn = now + ms(120);
        let drawn = first.at(turn);
        let on = Way::between(ALL[1], ALL[2], Some((&first, drawn)), false, turn);
        // The still of both starts where they were.
        near(on.at(turn) + on.beside - on.taken_at, 0.);
        near(on.speed(turn) / first.speed(turn), 1.);
    }

    #[test]
    fn turning_round_starts_where_both_places_are() {
        let now = Instant::now();
        let first = Way::between(ALL[0], ALL[1], None, false, now);
        let turn = now + ms(120);
        let drawn = first.at(turn);
        let back = Way::between(ALL[1], ALL[0], Some((&first, drawn)), true, turn);
        near(back.at(turn), drawn - 1.);
        near(back.at(turn) + back.beside - back.taken_at, 0.);
        assert!(back.span < first.span);

        // And once more, half way back.
        let again = turn + ms(100);
        let drawn = back.at(again);
        let on = Way::between(ALL[0], ALL[1], Some((&back, drawn)), true, again);
        near(on.at(again), drawn + 1.);

        // Two places in one still cannot part again: the next one is new.
        let third = Way::between(ALL[1], ALL[2], Some((&first, 0.5)), false, turn);
        let back = Way::between(ALL[2], ALL[1], Some((&third, 0.5)), true, turn);
        assert_eq!((back.from, back.taken_at), (-1., 0.));
    }

    #[test]
    fn the_mark_goes_on_from_where_it_is() {
        let trail = trail_on(&Vec::new(), ALL[0], 1.);
        assert_eq!(trail, [(ALL[0], 1.)]);
        let turned = trail_on(&trail, ALL[1], 0.25);
        assert_eq!(turned, [(ALL[0], 0.75), (ALL[1], 0.25)]);
        assert_eq!(
            trail_on(&turned, ALL[0], 0.5),
            [(ALL[0], 0.875), (ALL[1], 0.125)]
        );
    }
}
