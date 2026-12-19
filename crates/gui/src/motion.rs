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
/// One in-and-out of the typing pulse.
pub const BREATH: Duration = Duration::from_millis(1400);

/// How recent a message has to be for its row to animate in.
///
/// The list mounts rows as they scroll into view, and an animation keyed to
/// mounting would replay on every scroll. Only a message that has *just*
/// arrived gets one.
pub const FRESH_WINDOW: chrono::TimeDelta = chrono::TimeDelta::seconds(4);

pub fn is_fresh(at: chrono::DateTime<chrono::Utc>) -> bool {
    let age = wacore::time::now_utc() - at;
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
        let now = wacore::time::now_utc();
        assert!(is_fresh(now));
        assert!(!is_fresh(now - chrono::TimeDelta::seconds(30)));
        // A clock skewed into the future does not animate forever.
        assert!(!is_fresh(now + chrono::TimeDelta::seconds(30)));
    }
}
