//! Native GPUI motion. Persistent spring IDs retain velocity across changes.
//! Keep movement inside fixed hit targets and measured message rows.
//! GPUI resolves animations immediately for system reduced motion.

use std::time::Duration;

use gpui::{Animation, AnimationExt as _, ElementId, IntoElement, Pixels, Styled, ease_out_quint};

/// How much the interface moves, chosen in Settings → Appearance.
///
/// Every helper here asks [`duration`] and [`travel`], so one setting scales
/// all of them together. Off keeps the interface whole and working, with
/// each animation finished the moment it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MotionLevel {
    Off,
    Minimal,
    #[default]
    Balanced,
    Expressive,
}

impl MotionLevel {
    pub const ALL: [Self; 4] = [Self::Off, Self::Minimal, Self::Balanced, Self::Expressive];

    pub fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Minimal => "minimal",
            Self::Balanced => "balanced",
            Self::Expressive => "expressive",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => crate::tr!(MotionOff),
            Self::Minimal => crate::tr!(MotionMinimal),
            Self::Balanced => crate::tr!(MotionBalanced),
            Self::Expressive => crate::tr!(MotionExpressive),
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.id() == id)
    }
}

static LEVEL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

/// Set the motion level for every animation drawn from now on.
pub fn set_level(level: MotionLevel) {
    LEVEL.store(level as u8, std::sync::atomic::Ordering::Relaxed);
}

/// The motion level in force.
pub fn level() -> MotionLevel {
    match LEVEL.load(std::sync::atomic::Ordering::Relaxed) {
        0 => MotionLevel::Off,
        1 => MotionLevel::Minimal,
        3 => MotionLevel::Expressive,
        _ => MotionLevel::Balanced,
    }
}

/// `base` at the motion level in force: shorter for Minimal, a little longer
/// for Expressive, and a single millisecond (done on its first frame) for Off.
pub fn duration(base: Duration) -> Duration {
    match level() {
        MotionLevel::Off => Duration::from_millis(1),
        MotionLevel::Minimal => base * 3 / 5,
        MotionLevel::Balanced => base,
        MotionLevel::Expressive => base * 27 / 20,
    }
}

/// How far something travels as it animates: nothing for Off and Minimal,
/// which fade only, and half again as far for Expressive.
pub fn travel(distance: Pixels) -> Pixels {
    match level() {
        MotionLevel::Off | MotionLevel::Minimal => Pixels::ZERO,
        MotionLevel::Balanced => distance,
        MotionLevel::Expressive => distance * 1.5,
    }
}

/// A view appearing: a chat being switched to, a panel opening.
pub const ENTER: Duration = Duration::from_millis(180);
/// Something arriving in a list: a new message.
pub const ARRIVE: Duration = Duration::from_millis(220);
/// A small acknowledgement: a badge changing.
pub const POP: Duration = Duration::from_millis(260);
/// One control taking another's place: send for record. Short, because it
/// happens on every first keystroke and must never be in the way.
pub const SWAP: Duration = Duration::from_millis(120);
/// Something changing where it stands: a vote coming in, an answer being
/// chosen, a row of a poll joining, leaving or moving.
pub const CHANGE: Duration = Duration::from_millis(280);
/// A part of the window opening beside or out of another, which makes room.
pub const UNFOLD: Duration = Duration::from_millis(320);
/// The way back of the same.
pub const FOLD: Duration = Duration::from_millis(200);
/// One in-and-out of the typing pulse.
pub const BREATH: Duration = Duration::from_millis(1400);

/// How long the message a jump led to stays marked. Not scaled by
/// [`duration`]: without motion the mark holds still and then goes, and it
/// has to be there long enough to be found.
pub const POINT_OUT: Duration = Duration::from_millis(1800);

/// How recent a message has to be for its row to animate in.
///
/// The list mounts rows as they scroll into view, and an animation keyed to
/// mounting would replay on every scroll. Only a message that has *just*
/// arrived gets one.
pub const FRESH_WINDOW: chrono::TimeDelta = chrono::TimeDelta::seconds(4);

pub fn is_fresh(at: chrono::DateTime<chrono::Utc>) -> bool {
    let age = velo_core::clock::now_utc() - at;
    age >= chrono::TimeDelta::zero() && age < FRESH_WINDOW
}

/// Minimal and Off never request recurring frames. Let the system's own
/// reduced-motion setting win even for a user who selected Expressive.
pub fn continuous(level: MotionLevel) -> bool {
    matches!(level, MotionLevel::Balanced | MotionLevel::Expressive)
}

fn delay_seconds(index: usize, level: MotionLevel) -> f32 {
    let interval = match level {
        MotionLevel::Off | MotionLevel::Minimal => 0.,
        MotionLevel::Balanced => 0.015,
        MotionLevel::Expressive => 0.022,
    };
    index.min(4) as f32 * interval
}

/// Response is local to the interaction. MotionLevel remains the user's global limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Profile {
    Snappy,
    Smooth,
    Bouncy,
    Interactive,
    Fluid,
    Instant,
}

impl Profile {
    fn resolve(self, mode: MotionLevel) -> Self {
        match (mode, self) {
            (MotionLevel::Off | MotionLevel::Minimal, _) => Self::Instant,
            (MotionLevel::Balanced, Self::Bouncy) => Self::Smooth,
            _ => self,
        }
    }

    fn spring(self) -> Option<gpui::SpringConfig> {
        let (stiffness, damping) = match self {
            Self::Snappy => (1600., 80.),
            Self::Smooth => (1156., 68.),
            Self::Bouncy => (1024., 53.),
            Self::Interactive => (2304., 96.),
            Self::Fluid => (784., 56.),
            Self::Instant => return None,
        };
        Some(gpui::SpringConfig::new(stiffness, damping, 1.))
    }
}

/// A layout transition has to be sampled before building the element tree.
/// Otherwise the rail paints one width while virtual rows wrap to another.
#[derive(Default)]
pub(crate) struct LayoutSpring {
    sample: Option<(wacore::time::Instant, gpui::SpringState, f32)>,
}

impl LayoutSpring {
    pub fn sample(&mut self, expanded: bool, window: &gpui::Window, cx: &gpui::App) -> f32 {
        let target = if expanded { 1. } else { 0. };
        let mode = level();
        let now = wacore::time::Instant::now();
        let rest = gpui::SpringState {
            position: target,
            velocity: 0.,
        };
        let Some((last, state, previous)) = self.sample else {
            self.sample = Some((now, rest, target));
            return target;
        };
        if state.position == target && state.velocity == 0.
            || !continuous(mode)
            || cx.reduce_motion()
        {
            self.sample = Some((now, rest, target));
            return target;
        }
        let spring = Profile::Fluid.spring().expect("fluid has a spring");
        // Integrate the old target up to the instant of interruption.
        let step = spring.step(
            state,
            previous,
            now.saturating_duration_since(last).as_secs_f32().min(0.10),
        );
        if spring.is_settled(step, target, 0.002) {
            self.sample = Some((now, rest, target));
            return target;
        }
        self.sample = Some((now, step, target));
        window.request_animation_frame();
        step.position.clamp(0., 1.)
    }
}

/// Something that opens and takes its room from the layout as it does, and
/// goes back the same way in less time.
///
/// Like [`LayoutSpring`] it is asked before the elements are built. Turned
/// around on the way, it goes back from where it is.
#[derive(Default)]
pub(crate) struct Passage {
    open: bool,
    /// Where it was when it last turned, and when that was. No time once it
    /// has arrived.
    from: f32,
    turned: Option<wacore::time::Instant>,
}

impl Passage {
    /// One that starts to open now.
    pub fn opening() -> Self {
        let mut passage = Self::default();
        passage.set(true);
        passage
    }

    pub fn set(&mut self, open: bool) {
        if self.open == open {
            return;
        }
        let now = wacore::time::Instant::now();
        self.from = self.position(now, self.span());
        self.open = open;
        self.turned = Some(now);
    }

    /// Arrive at once.
    pub fn finish(&mut self) {
        self.turned = None;
    }

    /// Whether it is open or opening.
    pub fn is_open(&self) -> bool {
        self.open
    }

    fn target(&self) -> f32 {
        if self.open { 1. } else { 0. }
    }

    fn span(&self) -> Duration {
        duration(if self.open { UNFOLD } else { FOLD })
    }

    fn position(&self, now: wacore::time::Instant, span: Duration) -> f32 {
        let target = self.target();
        let Some(turned) = self.turned else {
            return target;
        };
        let t = now.saturating_duration_since(turned).as_secs_f32()
            / span.as_secs_f32().max(f32::EPSILON);
        self.from + (target - self.from) * ease_out(t)
    }

    /// How far it is open, from 0 to 1.
    pub fn sample(&mut self, window: &gpui::Window, cx: &gpui::App) -> f32 {
        if !continuous(level()) || cx.reduce_motion() {
            self.finish();
        }
        let now = wacore::time::Instant::now();
        let span = self.span();
        if self
            .turned
            .is_some_and(|turned| now.saturating_duration_since(turned) >= span)
        {
            self.finish();
        }
        if self.turned.is_some() {
            window.request_animation_frame();
        }
        self.position(now, span)
    }
}

/// Quick at first and slow at the end.
pub(crate) fn ease_out(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

/// The spring that has come to rest after `span`, without going past.
fn settling(span: Duration) -> gpui::SpringConfig {
    // A critically damped spring is within two percent after 5.8 / omega.
    let omega = 5.8 / span.as_secs_f32().max(0.001);
    gpui::SpringConfig::new(omega * omega, 2. * omega, 1.)
}

/// [`glide`] that takes `span`. A target that moves on the way carries the
/// speed along.
pub(crate) fn glide_over<E: IntoElement + 'static>(
    span: Duration,
    element: E,
    id: impl Into<ElementId>,
    target: f32,
    paint: impl FnOnce(E, f32) -> E + 'static,
) -> gpui::AnyElement {
    if !continuous(level()) {
        return paint(element, target).into_any_element();
    }
    element
        .with_spring(
            id,
            gpui::SpringAnimation::new(settling(duration(span)))
                .to(target)
                .with_epsilon(0.002),
            paint,
        )
        .into_any_element()
}

/// Play `paint` from 0 to 1 once for each new `id`, slow at the end.
pub(crate) fn play<E: IntoElement + 'static>(
    span: Duration,
    element: E,
    id: impl Into<ElementId>,
    paint: impl Fn(E, f32) -> E + 'static,
) -> gpui::AnyElement {
    if !continuous(level()) {
        return paint(element, 1.).into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(duration(span)).with_easing(ease_out),
            paint,
        )
        .into_any_element()
}

/// Drive a stable element between two states with GPUI's frame clock.
/// No timer, no queued transitions and no initial animation on mount.
pub fn transition<E: IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    selected: bool,
    paint: impl FnOnce(E, f32) -> E + 'static,
) -> gpui::AnyElement {
    transition_with(Profile::Snappy, element, id, selected, paint)
}

pub(crate) fn transition_with<E: IntoElement + 'static>(
    profile: Profile,
    element: E,
    id: impl Into<ElementId>,
    selected: bool,
    paint: impl FnOnce(E, f32) -> E + 'static,
) -> gpui::AnyElement {
    let target = if selected { 1.0 } else { 0.0 };
    let Some(spring) = profile.resolve(level()).spring() else {
        return paint(element, target).into_any_element();
    };
    element
        .with_spring(
            id,
            gpui::SpringAnimation::new(spring)
                .to(target)
                .with_epsilon(0.002),
            paint,
        )
        .into_any_element()
}

/// Spring a value towards `target`: a tab's marker, how full a bar is. Unlike
/// [`transition`] the resting places are not just on and off. Nothing moves
/// on mount.
pub(crate) fn glide<E: IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    target: f32,
    paint: impl FnOnce(E, f32) -> E + 'static,
) -> gpui::AnyElement {
    let Some(spring) = Profile::Smooth.resolve(level()).spring() else {
        return paint(element, target).into_any_element();
    };
    element
        .with_spring(
            id,
            gpui::SpringAnimation::new(spring)
                .to(target)
                .with_epsilon(0.002),
            paint,
        )
        .into_any_element()
}

/// Fade in from transparent.
pub fn fade_in<E>(element: E, id: impl Into<ElementId>) -> impl IntoElement
where
    E: IntoElement + Styled + 'static,
{
    if level() == MotionLevel::Off {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(duration(ENTER)).with_easing(ease_out_quint()),
            |el, t| el.opacity(t),
        )
        .into_any_element()
}

/// A one-shot arrival uses the same analytic spring as interruptible controls.
/// Sample elapsed time directly so dropped frames never extend the animation.
/// Opacity is kept separate from the slight Expressive overshoot.
fn arrival(mode: MotionLevel, t: f32) -> f32 {
    if t >= 1. || mode == MotionLevel::Off {
        return 1.;
    }
    if mode == MotionLevel::Minimal {
        return 1. - (1. - t).powi(3);
    }
    let seconds = if mode == MotionLevel::Expressive {
        0.30
    } else {
        0.23
    };
    let Some(spring) = Profile::Bouncy.resolve(mode).spring() else {
        return 1.;
    };
    spring
        .step(
            gpui::SpringState {
                position: 0.,
                velocity: 0.,
            },
            1.,
            t * seconds,
        )
        .position
}

/// Arm motion only for newly appended messages in the visible conversation.
/// Keep no message bodies, and bound bursts even if the list isn't painting.
#[derive(Default)]
pub(crate) struct Arrivals(std::collections::VecDeque<(String, String, wacore::time::Instant)>);

impl Arrivals {
    #[cfg(test)]
    pub(crate) fn count(&self) -> usize {
        self.0.len()
    }
    pub(crate) fn record(&mut self, jid: &str, id: &str) {
        if self.0.len() == 24 {
            self.0.pop_front();
        }
        self.0
            .push_back((jid.to_owned(), id.to_owned(), wacore::time::Instant::now()));
    }
    pub(crate) fn assigned(&mut self, jid: &str, local: &str, id: &str) {
        if let Some((_, key, _)) = self
            .0
            .iter_mut()
            .rev()
            .find(|(j, k, _)| j == jid && k == local)
        {
            id.clone_into(key);
        }
    }

    pub(crate) fn start(&self, jid: &str, id: &str) -> Option<wacore::time::Instant> {
        let limit = duration(ARRIVE);
        self.0
            .iter()
            .rev()
            .take_while(|(_, _, at)| at.elapsed() < limit)
            .find(|(chat, message, _)| chat == jid && message == id)
            .map(|(_, _, at)| *at)
    }
}

/// Use the live event's clock so a remounted row continues from the same
/// point. Relative paint offsets leave virtual-list measurements intact.
pub(crate) fn message_in<E: IntoElement + Styled + 'static>(
    element: E,
    id: ElementId,
    at: wacore::time::Instant,
    outgoing: bool,
    distance: Pixels,
) -> gpui::AnyElement {
    let mode = level();
    let span = duration(ARRIVE);
    let travel = travel(distance);
    let remaining = span.saturating_sub(at.elapsed());
    if remaining.is_zero() || mode == MotionLevel::Off {
        return element.into_any_element();
    }
    element
        .with_animation(id, Animation::new(remaining), move |el, _| {
            let t = (at.elapsed().as_secs_f32() / span.as_secs_f32()).min(1.);
            let offset = travel * (1. - arrival(mode, t));
            el.relative()
                .top(offset * if outgoing { 1.5 } else { 0.75 })
                .left(offset * if outgoing { 0.35 } else { -0.45 })
                .opacity(0.4 + 0.6 * (t * 2.5).min(1.))
        })
        .into_any_element()
}

/// How strong the mark on a message is, `t` of the way through
/// [`POINT_OUT`]: it holds, and then fades once.
fn mark_strength(t: f32) -> f32 {
    const HOLD: f32 = 0.4;
    let fading = ((t - HOLD) / (1. - HOLD)).clamp(0., 1.);
    1. - fading * fading * (3. - 2. * fading)
}

/// Mark the row a jump led to, so the eye does not have to look for it.
///
/// `mark` is laid over the row rather than put around it: the row keeps its
/// height, its element ids and its clicks. `at` is when the jump happened, so
/// a row that is drawn again carries on where it was.
pub(crate) fn pointed_out<E: IntoElement + Styled + 'static>(
    mark: E,
    id: impl Into<ElementId>,
    at: wacore::time::Instant,
    still: bool,
) -> gpui::AnyElement {
    let remaining = POINT_OUT.saturating_sub(at.elapsed());
    if remaining.is_zero() {
        return mark.opacity(0.).into_any_element();
    }
    if still || level() == MotionLevel::Off {
        return mark.into_any_element();
    }
    mark.with_animation(id, Animation::new(remaining), move |el, _| {
        el.opacity(mark_strength(
            at.elapsed().as_secs_f32() / POINT_OUT.as_secs_f32(),
        ))
    })
    .into_any_element()
}

/// Fade in while rising `distance` into place.
pub fn rise_in<E>(element: E, id: impl Into<ElementId>, distance: Pixels) -> impl IntoElement
where
    E: IntoElement + Styled + 'static,
{
    if level() == MotionLevel::Off {
        return element.into_any_element();
    }
    let distance = travel(distance);
    let mode = level();
    element
        .with_animation(id, Animation::new(duration(ARRIVE)), move |el, t| {
            el.relative()
                .top(distance * (1.0 - arrival(mode, t)))
                .opacity((t * 2.).min(1.))
        })
        .into_any_element()
}

/// One of a list arriving together, each a beat after the one before: a
/// menu's rows cascading in. `index` is the row's place in the list.
pub fn stagger_in<E>(
    element: E,
    id: impl Into<ElementId>,
    index: usize,
    distance: Pixels,
) -> impl IntoElement
where
    E: IntoElement + Styled + 'static,
{
    if level() == MotionLevel::Off {
        return element.into_any_element();
    }
    let distance = travel(distance);
    let each = duration(ARRIVE).as_secs_f32();
    let mode = level();
    let delay = delay_seconds(index, mode);
    let total = each + delay;
    element
        .with_animation(
            id,
            Animation::new(Duration::from_secs_f32(total.max(0.001))),
            move |el, t| {
                let local = if each <= 0.0 {
                    1.0
                } else {
                    ((t * total - delay) / each).clamp(0.0, 1.0)
                };
                let eased = arrival(mode, local);
                el.relative()
                    .top(distance * (1.0 - eased))
                    .opacity(eased.min(1.))
            },
        )
        .into_any_element()
}

/// Fade in while sliding `distance` in from the right — a side panel.
pub fn slide_in_right<E>(element: E, id: impl Into<ElementId>, distance: Pixels) -> impl IntoElement
where
    E: IntoElement + Styled + 'static,
{
    if level() == MotionLevel::Off {
        return element.into_any_element();
    }
    let distance = travel(distance);
    let mode = level();
    element
        .with_animation(id, Animation::new(duration(ARRIVE)), move |el, t| {
            el.relative()
                .left(distance * (1.0 - arrival(mode, t)))
                .opacity((t * 2.).min(1.))
        })
        .into_any_element()
}

/// A quick fade for a control that has just replaced another in the same
/// place. Opacity only: the control's box is the one it replaced.
pub fn swap_in<E>(element: E, id: impl Into<ElementId>) -> impl IntoElement
where
    E: IntoElement + Styled + 'static,
{
    if level() == MotionLevel::Off {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(duration(SWAP)).with_easing(ease_out_quint()),
            |el, t| el.opacity(t),
        )
        .into_any_element()
}

/// A slow, recurring pulse for something happening right now — someone
/// typing. The one looping motion in the app, and it only runs while the
/// thing it describes does.
pub fn breathe<E>(element: E, id: impl Into<ElementId>) -> impl IntoElement
where
    E: IntoElement + Styled + 'static,
{
    if !continuous(level()) {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(duration(BREATH))
                .repeat_synced()
                .with_max_fps(30.)
                .with_easing(gpui::pulsating_between(0.55, 1.0)),
            |el, t| el.opacity(t),
        )
        .into_any_element()
}

/// A single fade for a changed badge or count.
pub fn pop_in<E>(element: E, id: impl Into<ElementId>) -> impl IntoElement
where
    E: IntoElement + Styled + 'static,
{
    if level() == MotionLevel::Off {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(duration(POP)).with_easing(ease_out_quint()),
            |el, t| el.opacity(0.35 + 0.65 * t),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_holds_and_then_fades_once() {
        assert_eq!(mark_strength(0.), 1.);
        assert_eq!(mark_strength(0.4), 1.);
        assert!(mark_strength(1.) < 0.001);
        let steps: Vec<f32> = (0..=20).map(|i| mark_strength(i as f32 / 20.)).collect();
        assert!(steps.is_sorted_by(|a, b| a >= b));
    }

    #[test]
    fn off_and_minimal_have_no_loop_or_cascade() {
        for mode in [MotionLevel::Off, MotionLevel::Minimal] {
            assert!(!continuous(mode));
            assert_eq!(delay_seconds(usize::MAX, mode), 0.);
        }
    }

    #[test]
    fn even_the_last_item_starts_in_under_a_tenth_of_a_second() {
        for mode in MotionLevel::ALL {
            assert!(delay_seconds(usize::MAX, mode) < 0.1);
            assert_eq!(delay_seconds(usize::MAX, mode), delay_seconds(4, mode));
        }
    }

    #[test]
    fn live_arrivals_are_scoped_and_bounded() {
        let mut arrivals = Arrivals::default();
        arrivals.record("room", "first");
        assert!(arrivals.start("other", "first").is_none());
        let clock = arrivals.0[0].2;
        arrivals.assigned("room", "first", "remote");
        assert_eq!(arrivals.0[0].1, "remote");
        assert_eq!(arrivals.0[0].2, clock);
        for n in 0..30 {
            arrivals.record("room", &n.to_string());
        }
        assert_eq!(arrivals.0.len(), 24);
        assert!(arrivals.start("room", "remote").is_none());
    }

    #[test]
    fn arrivals_settle_without_overshooting_in_balanced_mode() {
        assert_eq!(arrival(MotionLevel::Off, 0.), 1.);
        for mode in [MotionLevel::Balanced, MotionLevel::Expressive] {
            assert_eq!(arrival(mode, 0.), 0.);
            assert_eq!(arrival(mode, 1.), 1.);
            let limit = if mode == MotionLevel::Expressive {
                1.012
            } else {
                1.
            };
            for frame in 0..=240 {
                assert!((0.0..=limit).contains(&arrival(mode, frame as f32 / 240.)));
            }
        }
    }

    #[test]
    fn interrupted_response_matches_across_display_rates() {
        for profile in [
            Profile::Snappy,
            Profile::Smooth,
            Profile::Bouncy,
            Profile::Interactive,
            Profile::Fluid,
        ] {
            for mode in [MotionLevel::Off, MotionLevel::Minimal] {
                assert!(profile.resolve(mode).spring().is_none());
            }
            let config = profile.spring().unwrap();
            for hz in [60, 90, 120, 144, 165, 240] {
                let dt = 1.0 / hz as f32;
                let mut state = gpui::SpringState {
                    position: 0.,
                    velocity: 0.,
                };
                for target in [1., 0., 1.] {
                    let expected = config.step(state, target, 0.08);
                    let frames = (0.08 / dt).floor() as usize;
                    for _ in 0..frames {
                        state = config.step(state, target, dt);
                    }
                    state = config.step(state, target, 0.08 - frames as f32 * dt);
                    assert!((state.position - expected.position).abs() < 0.0001);
                    assert!((state.velocity - expected.velocity).abs() < 0.001);
                }
                assert!((config.step(state, 1., 0.5).position - 1.).abs() < 0.001);
            }
        }
    }

    #[test]
    fn only_just_arrived_messages_are_fresh() {
        let now = velo_core::clock::now_utc();
        assert!(is_fresh(now));
        assert!(!is_fresh(now - chrono::TimeDelta::seconds(30)));
        // A clock skewed into the future does not animate forever.
        assert!(!is_fresh(now + chrono::TimeDelta::seconds(30)));
    }

    #[test]
    fn a_passage_turns_around_where_it_is_and_goes_back_sooner() {
        let start = wacore::time::Instant::now();
        let mut passage = Passage {
            open: true,
            from: 0.,
            turned: Some(start),
        };
        assert_eq!(passage.position(start, UNFOLD), 0.);
        let half = start + UNFOLD / 2;
        let reached = passage.position(half, UNFOLD);
        assert!(reached > 0.5 && reached < 1.);
        assert_eq!(passage.position(start + UNFOLD, UNFOLD), 1.);
        passage.from = reached;
        passage.open = false;
        passage.turned = Some(half);
        assert_eq!(passage.position(half, FOLD), reached);
        assert_eq!(passage.position(half + FOLD, FOLD), 0.);
        passage.finish();
        assert_eq!(passage.position(half, FOLD), 0.);
        assert!(FOLD < UNFOLD);
    }

    #[test]
    fn a_settling_spring_rests_on_time_and_never_goes_past() {
        let spring = settling(CHANGE);
        let mut state = gpui::SpringState {
            position: 0.,
            velocity: 0.,
        };
        let step = CHANGE.as_secs_f32() / 40.;
        for _ in 0..40 {
            state = spring.step(state, 1., step);
            assert!(state.position <= 1.001);
        }
        assert!(state.position > 0.97, "{}", state.position);
    }
}
