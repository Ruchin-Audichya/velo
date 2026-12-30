//! How far an entry of the call list is open, while it is moving.
//!
//! Sampled before the list is laid out: the height of the entry, the arrows
//! on their way and the texts fading over each other all follow one number.

use std::time::Duration;

use wacore::time::Instant;

/// From 0, closed, to 1, open. It can turn round anywhere on the way.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Slide {
    from: f32,
    to: f32,
    since: Option<(Instant, Duration)>,
}

impl Slide {
    /// Where it is going, or is.
    pub fn is_open(&self) -> bool {
        self.to > 0.5
    }

    pub fn at(&self, now: Instant) -> f32 {
        self.since.map_or(self.to, |(since, span)| {
            between(
                self.from,
                self.to,
                now.saturating_duration_since(since),
                span,
            )
        })
    }

    pub fn moving(&self, now: Instant) -> bool {
        self.since
            .is_some_and(|(since, span)| now.saturating_duration_since(since) < span)
    }

    /// Go to `open`, all the way in `span` and part of it in that much less.
    /// Without a span it is there at once.
    pub fn go(&mut self, open: bool, span: Option<Duration>, now: Instant) {
        self.from = self.at(now);
        self.to = if open { 1. } else { 0. };
        self.since = span
            .map(|span| span.mul_f32((self.to - self.from).abs()))
            .filter(|span| !span.is_zero())
            .map(|span| (now, span));
    }
}

/// Ease-out: most of the way at the start.
fn between(from: f32, to: f32, elapsed: Duration, span: Duration) -> f32 {
    if elapsed >= span {
        return to;
    }
    let left = 1. - elapsed.as_secs_f32() / span.as_secs_f32();
    to + (from - to) * left.powi(3)
}

/// How much of the way is done after the first third of the time, which is
/// when one set of texts has gone and the other begins to come.
const HANDOVER: f32 = 0.7;

/// How visible the texts of the closed entry are.
pub(super) fn closed_ink(open: f32) -> f32 {
    (1. - open / HANDOVER).clamp(0., 1.)
}

/// And those of the open one.
pub(super) fn open_ink(open: f32) -> f32 {
    ((open - HANDOVER) / (1. - HANDOVER)).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::{Slide, between, closed_ink, open_ink};
    use std::time::Duration;
    use wacore::time::Instant;

    const SPAN: Duration = Duration::from_millis(300);

    #[test]
    fn the_texts_change_over_after_a_third_of_the_time() {
        let third = between(0., 1., SPAN / 3, SPAN);
        assert!(closed_ink(third) < 0.02, "{third}");
        assert!(open_ink(third) < 0.02, "{third}");
        assert_eq!((closed_ink(0.), open_ink(0.)), (1., 0.));
        assert_eq!((closed_ink(1.), open_ink(1.)), (0., 1.));
    }

    #[test]
    fn it_turns_round_from_where_it_is() {
        let start = Instant::now();
        let mut slide = Slide::default();
        slide.go(true, Some(SPAN), start);
        let middle = start + Duration::from_millis(100);
        let there = slide.at(middle);
        assert!(there > 0.5 && there < 1.);
        slide.go(false, Some(SPAN), middle);
        assert!((slide.at(middle) - there).abs() < 0.001);
        assert!(!slide.is_open());
        let end = middle + SPAN;
        assert_eq!(slide.at(end), 0.);
        assert!(!slide.moving(end));
    }

    #[test]
    fn without_a_span_it_is_there_at_once() {
        let now = Instant::now();
        let mut slide = Slide::default();
        slide.go(true, None, now);
        assert_eq!(slide.at(now), 1.);
        assert!(!slide.moving(now));
    }
}
