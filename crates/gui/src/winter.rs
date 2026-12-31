//! Snow, from 5 December to 5 January.
//!
//! It is there to be found and never to be in the way. A flurry lasts twenty
//! seconds: when Velo opens, when somebody comes back after a while, and when
//! they ask for one. After that only a little snow lies on the message box, and
//! nothing is drawn again for it. The flakes fall behind the
//! messages, so no word is ever crossed, and no click ever meets them.
//!
//! The Winter theme is worn for the same weeks: see [`Preset::is_winter`].
//!
//! None of it moves with reduced motion, during a call or in battery saver.
//! Where every flake is follows from the time alone, so there is nothing to
//! keep between frames.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use chrono::{Datelike as _, Timelike as _};
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, Hsla, IntoElement, ParentElement as _,
    PathBuilder, Pixels, Radians, Styled as _, TransformationMatrix, Window, canvas, div, fill,
    point, px, size,
};
use wacore::time::Instant;

use crate::theme::ActiveProductTheme as _;
#[cfg(doc)]
use crate::theme::Preset;

/// From the first flake to the last one landing.
const FLURRY: Duration = Duration::from_secs(20);
/// Somebody who was away this long is greeted again.
const AWAY: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
struct Sky {
    greeted: bool,
    /// When the flurry began, and its number: a new one is a new animation.
    flurry: Option<(Instant, u64)>,
    count: u64,
}

static SKY: Mutex<Sky> = Mutex::new(Sky {
    greeted: false,
    flurry: None,
    count: 0,
});

fn sky() -> std::sync::MutexGuard<'static, Sky> {
    SKY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether snow falls on this day, in the place the computer is in.
fn season_on(month: u32, day: u32) -> bool {
    (month == 12 && day >= 5) || (month == 1 && day <= 5)
}

pub fn season() -> bool {
    #[cfg(test)]
    if !tests::snows_here() {
        return false;
    }
    let today = velo_core::clock::now_utc().with_timezone(&chrono::Local);
    season_on(today.month(), today.day())
}

/// It is the season, and the snow was not switched off.
pub fn on() -> bool {
    season() && !crate::labs::current().no_snow
}

pub fn new_year() -> bool {
    let today = velo_core::clock::now_utc().with_timezone(&chrono::Local);
    on() && (today.month(), today.day()) == (1, 1)
}

/// Whether a message is asking for snow.
pub fn asked_for(text: &str) -> bool {
    ['❄', '☃', '⛄', '🎄']
        .iter()
        .any(|sign| text.contains(*sign))
}

/// Let it snow for a while, now.
pub fn snow(cx: &App) {
    if !on() || cx.reduce_motion() || !crate::motion::continuous(crate::motion::level()) {
        return;
    }
    if crate::platform::snow::saving_power() {
        return;
    }
    let mut sky = sky();
    sky.greeted = true;
    sky.count += 1;
    sky.flurry = Some((Instant::now(), sky.count));
    drop(sky);
    if !crate::labs::current().no_taskbar_snow {
        crate::platform::snow::fall();
    }
}

/// Show what was just chosen: a flurry from its first flake, or none.
pub fn show(cx: &App) {
    hush();
    snow(cx);
}

/// Seconds until the day after this moment, and one to be past midnight.
fn until_tomorrow(now: chrono::NaiveTime) -> u64 {
    u64::from(86_400u32.saturating_sub(now.num_seconds_from_midnight())) + 1
}

/// Draw the windows again when a day of the season begins, and on the one
/// after the last. A window left open over midnight would keep its snow until
/// something else changed in it.
fn watch_the_days(cx: &App) {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if !season() || WATCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    cx.spawn(async move |cx| {
        let today = || velo_core::clock::now_utc().with_timezone(&chrono::Local);
        let mut day = today().date_naive();
        while season() {
            // An hour at most: the computer may sleep, or its clock be set.
            let wait = until_tomorrow(today().time()).min(60 * 60);
            cx.background_executor()
                .timer(Duration::from_secs(wait))
                .await;
            if today().date_naive() != day {
                day = today().date_naive();
                cx.update(|cx| {
                    // The Winter theme comes off with the last of the snow.
                    crate::theme::follow_appearance(cx);
                    cx.refresh_windows();
                });
            }
        }
        WATCHING.store(false, Ordering::Release);
    })
    .detach();
}

/// The first time the chats are on the screen.
pub fn greet(cx: &App) {
    watch_the_days(cx);
    if !sky().greeted {
        snow(cx);
    }
}

/// Somebody is back, after `away`.
pub fn welcome_back(away: Duration, cx: &App) {
    if away >= AWAY {
        snow(cx);
    }
}

/// No flake moves any more: a call began, or the snow was switched off.
pub fn hush() {
    if sky().flurry.take().is_some() {
        crate::platform::snow::stop();
    }
}

/// The snow of a conversation, for behind its messages.
pub fn layer(id: &'static str, cx: &App) -> AnyElement {
    let ink = ink(cx);
    drawn(id, cx, move |t, bounds, window, cx| {
        if let Some(t) = t {
            for flake in flakes(t, bounds.size.width.into(), bounds.size.height.into()) {
                paint_flake(&flake, bounds, ink, window, cx);
            }
        }
    })
}

/// The snow that has come to rest at the foot of an empty screen.
pub fn drift(id: &'static str, cx: &App) -> AnyElement {
    let ink = ink(cx);
    drawn(id, cx, move |t, bounds, window, _| {
        paint_drift(bounds, lying(t), ink, window);
    })
}

/// The snow that has come to rest on something with round corners.
pub fn cap(id: &'static str, radius: Pixels, cx: &App) -> AnyElement {
    let ink = if cx.product().preset.is_dark() {
        gpui::hsla(0.58, 0.35, 0.93, 0.92)
    } else {
        gpui::hsla(0.58, 0.55, 0.88, 1.)
    };
    drawn(id, cx, move |t, bounds, window, _| {
        paint_cap(bounds, radius.into(), lying(t), ink, window);
    })
}

/// How much of what falls in a flurry is down. All of it, after one.
///
/// It grows in steps too small to see. GPUI keeps the shapes it has built, and
/// a new one in every frame would fill that store: some thirty megabytes of
/// snow that nobody draws again.
fn lying(t: Option<f32>) -> f32 {
    const STEPS: f32 = 32.;
    t.map_or(1., |t| {
        ((t / FLURRY.as_secs_f32()).clamp(0., 1.) * STEPS).floor() / STEPS
    })
}

/// Something of snow over the whole of its parent, drawn again only while a
/// flurry lasts. It takes no click.
///
/// The Winter theme keeps what lies when the falling snow is switched off.
fn drawn(
    id: &'static str,
    cx: &App,
    paint: impl Fn(Option<f32>, Bounds<Pixels>, &mut Window, &mut App) + Clone + 'static,
) -> AnyElement {
    if !on() && !(season() && cx.product().preset.is_winter()) {
        return gpui::Empty.into_any_element();
    }
    let picture = move |t: Option<f32>| {
        let paint = paint.clone();
        canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| paint(t, bounds, window, cx),
        )
        .size_full()
    };
    let ground = div().absolute().inset_0();
    let flurry = sky().flurry;
    let Some((at, number)) = flurry.filter(|(at, _)| at.elapsed() < FLURRY) else {
        return ground.child(picture(None)).into_any_element();
    };
    ground
        .with_animation(
            gpui::SharedString::from(format!("{id}-{number}")),
            // The whole length, always: the animation measures from its own
            // start, and one that grows shorter with each frame is over at the
            // half. The end is the line above, by the clock.
            Animation::new(FLURRY).with_max_fps(30.),
            // By the clock and not by the animation: another chat carries on
            // where this one was.
            move |ground, _| ground.child(picture(Some(at.elapsed().as_secs_f32()))),
        )
        .into_any_element()
}

/// White on a dark ground. On a light one, the blue of a shadow in snow.
fn ink(cx: &App) -> Hsla {
    if cx.product().preset.is_dark() {
        gpui::hsla(0.58, 0.45, 0.96, 1.)
    } else {
        gpui::hsla(0.58, 0.42, 0.62, 1.)
    }
}

/// The blue of light in ice.
const ICE: u32 = 0xbae6fd;

/// A thin line of frost around a message in the Winter theme. Drawn inside
/// the bubble, so nothing in it moves by a pixel.
pub fn frost_edge() -> gpui::BoxShadow {
    gpui::BoxShadow::new(px(0.), px(0.), Hsla::from(gpui::rgb(ICE)).opacity(0.25))
        .spread_radius(px(1.))
        .inset()
}

/// Light on the upper edge of a bar in the Winter theme, and its own shadow.
pub fn frost_rim(cx: &App) -> Vec<gpui::BoxShadow> {
    let light = if cx.product().preset.is_dark() {
        Hsla::from(gpui::rgb(ICE)).opacity(0.22)
    } else {
        gpui::white().opacity(0.9)
    };
    vec![
        gpui::BoxShadow::new(px(0.), px(2.), gpui::black().opacity(0.12)).blur_radius(px(6.)),
        gpui::BoxShadow::new(px(0.), px(1.), light).inset(),
    ]
}

/// One flake at one moment, from the top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Flake {
    x: f32,
    y: f32,
    size: f32,
    alpha: f32,
    /// Drawn with its six arms, turned this far.
    arms: Option<f32>,
}

/// A number from 0 to 1 that is always the same for the same `n`.
pub(crate) fn unit(n: u32) -> f32 {
    let mut n = n.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    n = (n ^ (n >> 15)).wrapping_mul(0x85eb_ca6b);
    n = (n ^ (n >> 13)).wrapping_mul(0xc2b2_ae35);
    ((n ^ (n >> 16)) >> 8) as f32 / (1 << 24) as f32
}

fn flakes(t: f32, width: f32, height: f32) -> impl Iterator<Item = Flake> {
    let count = (width * height / 7_000.).clamp(24., 130.) as u32;
    (0..count).filter_map(move |i| {
        let of = |what: u32| unit(i * 8 + what);
        // The near ones are larger, brighter and faster.
        let near = of(0);
        let life = 9.5 - 4. * near;
        let born = of(1) * (FLURRY.as_secs_f32() - life);
        let way = (t - born) / life;
        if !(0. ..1.).contains(&way) {
            return None;
        }
        let arms = i % 7 == 3;
        let size = if arms {
            9. + 6. * near
        } else {
            2. + 3.2 * near
        };
        let sway = (t * (0.5 + of(3)) + of(4) * 6.).sin() * (6. + 14. * near);
        Some(Flake {
            x: of(2) * width + sway,
            y: way * (height + size) - size,
            size,
            // Out of the sky and into the ground without a jump.
            alpha: (0.35 + 0.4 * near) * (way * 12.).min(1.) * ((1. - way) * 9.).min(1.),
            arms: arms.then(|| t * (of(5) - 0.5) * 1.6),
        })
    })
}

fn paint_flake(flake: &Flake, bounds: Bounds<Pixels>, ink: Hsla, window: &mut Window, cx: &App) {
    let at = bounds.origin + point(px(flake.x), px(flake.y));
    let area = Bounds::new(at, size(px(flake.size), px(flake.size)));
    let colour = ink.opacity(flake.alpha);
    let Some(turn) = flake.arms else {
        window.paint_quad(fill(area, colour).corner_radii(px(flake.size / 2.)));
        return;
    };
    let middle = area.center().scale(window.scale_factor());
    let back = point(
        gpui::ScaledPixels::from(0.) - middle.x,
        gpui::ScaledPixels::from(0.) - middle.y,
    );
    let turned = TransformationMatrix::unit()
        .translate(middle)
        .rotate(Radians(turn))
        .translate(back);
    // Decoration: a flake that cannot be drawn is a flake less.
    let _ = window.paint_svg(area, "icons/snowflake.svg".into(), None, turned, colour, cx);
}

/// What lies at the foot, `lying` of the way to its full height.
fn paint_drift(bounds: Bounds<Pixels>, lying: f32, ink: Hsla, window: &mut Window) {
    if lying <= 0.02 || f32::from(bounds.size.height) < 160. {
        return;
    }
    let width = f32::from(bounds.size.width);
    for (layer, (height, alpha)) in [(20., 0.16), (12., 0.26)].into_iter().enumerate() {
        let top = |x: f32| {
            let wave = (x / 97. + layer as f32 * 2.1).sin() * 0.28 + (x / 41.).sin() * 0.12;
            bounds.bottom() - px(height * lying * (0.72 + wave))
        };
        let mut path = PathBuilder::fill();
        path.move_to(point(bounds.left(), bounds.bottom()));
        let steps = (width / 14.).ceil().max(1.) as usize;
        for step in 0..=steps {
            let x = width * step as f32 / steps as f32;
            path.line_to(point(bounds.left() + px(x), top(x)));
        }
        path.line_to(point(bounds.right(), bounds.bottom()));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, ink.opacity(alpha));
        }
    }
}

/// A cushion along the upper edge, thinner towards the round corners.
fn paint_cap(bounds: Bounds<Pixels>, radius: f32, lying: f32, ink: Hsla, window: &mut Window) {
    let width = f32::from(bounds.size.width);
    let radius = radius.min(f32::from(bounds.size.height) / 2.);
    if lying <= 0.02 || width < radius * 4. {
        return;
    }
    let (from, to) = (radius * 0.35, width - radius * 0.35);
    // How far down the edge is there.
    let edge = |x: f32| {
        let inside = (radius - x.min(width - x)).max(0.);
        radius - (radius * radius - inside * inside).sqrt()
    };
    let steps = ((to - from) / 5.).ceil().max(2.) as usize;
    let x = |step: usize| from + (to - from) * step as f32 / steps as f32;
    let spot = |x: f32, up: f32| bounds.origin + point(px(x), px(edge(x) - up));
    let mut path = PathBuilder::fill();
    path.move_to(spot(from, -1.));
    for step in 0..=steps {
        let x = x(step);
        let end = ((x - from).min(to - x) / 26.).clamp(0., 1.);
        let wave = (x / 71.).sin() * 0.22 + (x / 27. + 1.3).sin() * 0.14;
        path.line_to(spot(
            x,
            7. * lying * (0.75 + wave) * (end * (2. - end)).sqrt(),
        ));
    }
    for step in (0..=steps).rev() {
        path.line_to(spot(x(step), -1.));
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

/// Tests and pictures of other things have no snow in them, whatever the day.
#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn snows_here() -> bool {
        std::env::var_os("VELO_REVIEW_SNOW").is_some()
    }

    #[test]
    fn the_season_is_a_month_around_new_year() {
        for (month, day, snow) in [
            (12, 4, false),
            (12, 5, true),
            (12, 31, true),
            (1, 1, true),
            (1, 5, true),
            (1, 6, false),
            (7, 5, false),
        ] {
            assert_eq!(season_on(month, day), snow, "{day}/{month}");
        }
    }

    #[test]
    fn a_flurry_begins_and_ends_with_an_empty_sky() {
        let end = FLURRY.as_secs_f32();
        assert_eq!(flakes(-0.1, 900., 700.).count(), 0);
        assert_eq!(flakes(end + 0.01, 900., 700.).count(), 0);
        let mut most = 0;
        for step in 0..200 {
            let t = end * step as f32 / 200.;
            for flake in flakes(t, 900., 700.) {
                assert!((0. ..=0.75).contains(&flake.alpha), "{flake:?}");
                assert!(flake.y <= 700. && flake.x > -30. && flake.x < 930.);
            }
            most = most.max(flakes(t, 900., 700.).count());
        }
        assert!((20..=75).contains(&most), "{most} at once");
    }

    #[test]
    fn the_day_after_is_looked_at_just_past_midnight() {
        let at = |h, m, s| chrono::NaiveTime::from_hms_opt(h, m, s).unwrap();
        assert_eq!(until_tomorrow(at(23, 59, 59)), 2);
        assert_eq!(until_tomorrow(at(0, 0, 0)), 86_401);
    }

    #[test]
    fn what_lies_has_few_shapes() {
        let mut shapes: Vec<f32> = (0..600)
            .map(|frame| lying(Some(frame as f32 / 30.)))
            .collect();
        shapes.dedup();
        assert!(shapes.len() <= 33, "{}", shapes.len());
        assert_eq!(
            (lying(Some(0.)), lying(Some(20.)), lying(None)),
            (0., 1., 1.)
        );
    }

    #[test]
    fn a_snowflake_in_a_message_asks_for_snow() {
        assert!(asked_for("see you ❄️"));
        assert!(asked_for("🎄"));
        assert!(!asked_for("snow"));
    }
}
