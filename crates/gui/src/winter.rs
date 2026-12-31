//! Snow, from 5 December to 5 January.
//!
//! It is there to be found and never to be in the way. A flurry lasts twenty
//! seconds: when Velo opens, when somebody comes back after a while, and when
//! they ask for one. After that only a little snow lies on the message box, and
//! nothing is drawn again for it. The flakes fall behind the
//! messages, so no word is ever crossed, and no click ever meets them. When
//! another window comes to the front the sky clears.
//!
//! The Winter theme is worn for the same weeks: see [`Preset::is_winter`].
//! With it the snow goes on falling for as long as Velo is in front.
//!
//! None of it moves with reduced motion, during a call or in battery saver.
//!
//! A flake is drawn once and then only moved, by GPUI and without the
//! conversation around it being drawn again. That happens a few times a
//! second at most, for the snow that gathers, and while the sky fills and
//! clears.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use chrono::{Datelike as _, Timelike as _};
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, Hsla, IntoElement, ParentElement as _,
    PathBuilder, Pixels, Point, Styled as _, TimedTransformation, Transformation, Window, canvas,
    div, point, px, radians, size, svg,
};
use wacore::time::Instant;

use crate::theme::ActiveProductTheme as _;
#[cfg(doc)]
use crate::theme::Preset;

/// From the first flake to the last one landing.
const FLURRY: Duration = Duration::from_secs(20);
/// Somebody who was away this long is greeted again.
const AWAY: Duration = Duration::from_secs(10 * 60);
/// How long the sky takes to fill, and to clear again.
const FILLS: f32 = 1.5;
const CLEARS: f32 = 3.;
/// How often the flakes move. Every second refresh of most screens.
const FRAMES: f32 = 30.;
/// A flake too small for arms: soft at its edge, like one out of focus. It
/// is not in the middle of its picture, so turning the picture sways it.
const DOT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><defs><radialGradient id="g"><stop offset="0.45"/><stop offset="1" stop-opacity="0"/></radialGradient></defs><circle cx="40" cy="24" r="8" fill="url(#g)"/></svg>"#;
/// How much larger that picture is than its flake.
const ROOM: f32 = 3.;

#[derive(Default)]
struct Sky {
    greeted: bool,
    flurry: Option<Flurry>,
    count: u64,
}

#[derive(Clone, Copy)]
struct Flurry {
    began: Instant,
    /// What was left out of it, to clear the sky early.
    skipped: Duration,
    /// A new one is a new animation.
    number: u64,
    /// It stays at its fullest until [`Flurry::clear`].
    lasts: bool,
}

impl Flurry {
    fn age(&self) -> Duration {
        let age = self.began.elapsed() + self.skipped;
        if self.lasts { age.min(full()) } else { age }
    }

    /// Leave out all but the end.
    fn clear(&mut self) {
        let age = self.age();
        self.began = Instant::now();
        self.skipped = age.max(full());
        self.lasts = false;
    }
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

/// Let it snow for a while, now. In the Winter theme, until something else
/// comes to the front.
pub fn snow(cx: &App) {
    if fall(cx) && !crate::labs::current().no_taskbar_snow {
        crate::platform::snow::fall();
    }
}

/// Snow in the window. Whether there may be any.
fn fall(cx: &App) -> bool {
    if !on() || !moves(cx) {
        return false;
    }
    let mut sky = sky();
    sky.greeted = true;
    // Snow that lasts is there already, and would begin again from nothing.
    if sky.flurry.is_none_or(|flurry| !flurry.lasts) {
        sky.count += 1;
        sky.flurry = Some(Flurry {
            began: Instant::now(),
            skipped: Duration::ZERO,
            number: sky.count,
            lasts: cx.product().preset.is_winter(),
        });
    }
    true
}

/// Whether anything may move that nobody waits for.
fn moves(cx: &App) -> bool {
    !cx.reduce_motion()
        && crate::motion::continuous(crate::motion::level())
        && !crate::platform::snow::saving_power()
}

/// From the first flake to the moment before the sky clears.
fn full() -> Duration {
    FLURRY - Duration::from_secs_f32(CLEARS)
}

/// Show what was just chosen: a flurry from its first flake, or none.
pub fn show(cx: &App) {
    hush();
    snow(cx);
}

/// Velo is not in front any more. What is in the air comes down and no more
/// follows it.
pub fn clear_up() {
    if let Some(flurry) = &mut sky().flurry {
        flurry.clear();
    }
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
    } else if cx.product().preset.is_winter() {
        fall(cx);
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
    let Some(mut flurry) = falling() else {
        return gpui::Empty.into_any_element();
    };
    if flurry.lasts && !(cx.product().preset.is_winter() && moves(cx)) {
        // Another theme, or battery saver came on.
        clear_up();
        flurry.clear();
    }
    let ink = ink(cx);
    let t = flurry.age().as_secs_f32();
    // The end is in `falling`, by the clock. This one only says when to look
    // again.
    let mut looks = Animation::new(FLURRY + Duration::from_secs(1));
    let look = if flurry.lasts && flurry.age() == full() {
        // The flakes go round by themselves. Is battery saver on by now?
        5.
    } else {
        next_look(t)
    };
    if flurry.lasts {
        looks = looks.repeat();
    }
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .with_animation(
            gpui::SharedString::from(format!("{id}-{}-{}", flurry.number, flurry.lasts)),
            looks.with_max_fps(1. / look),
            move |ground, _| {
                let ink = ink.opacity(sky_at(flurry.age().as_secs_f32()));
                ground.child(
                    canvas(
                        move |bounds, window, cx| flakes_in(bounds, ink, window, cx),
                        // As one layer, which lies under all that is painted
                        // later wherever its flakes have got to by then.
                        |bounds, mut flakes, window, cx| {
                            window.paint_layer(bounds, |window| {
                                for flake in &mut flakes {
                                    flake.paint(window, cx);
                                }
                            });
                        },
                    )
                    .size_full(),
                )
            },
        )
        .into_any_element()
}

/// The flurry that is in the air, if there is one.
fn falling() -> Option<Flurry> {
    let flurry = sky().flurry;
    flurry.filter(|flurry| on() && flurry.age() < FLURRY)
}

/// How full the sky is, from 0 to 1.
fn sky_at(t: f32) -> f32 {
    let left = FLURRY.as_secs_f32() - t;
    let part = (t / FILLS).min(left / CLEARS).clamp(0., 1.);
    part * part * (3. - 2. * part)
}

/// Seconds until the snow has to be drawn again and not only moved: often
/// while the sky fills and clears, seldom while it is full.
fn next_look(t: f32) -> f32 {
    const OFTEN: f32 = 1. / 10.;
    let clears = FLURRY.as_secs_f32() - CLEARS;
    if (FILLS..clears).contains(&t) {
        (clears - t).clamp(OFTEN, 0.5)
    } else {
        OFTEN
    }
}

/// The snow that has come to rest at the foot of an empty screen.
pub fn drift(_: &'static str, cx: &App) -> AnyElement {
    let ink = ink(cx);
    resting(cx, move |bounds, lying, window| {
        paint_drift(bounds, lying, ink, window)
    })
}

/// The snow that has come to rest on something with round corners.
pub fn cap(_: &'static str, radius: Pixels, cx: &App) -> AnyElement {
    let ink = if cx.product().preset.is_dark() {
        gpui::hsla(0.58, 0.35, 0.93, 0.92)
    } else {
        gpui::hsla(0.58, 0.55, 0.88, 1.)
    };
    resting(cx, move |bounds, lying, window| {
        paint_cap(bounds, radius.into(), lying, ink, window)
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

/// Snow that lies on its parent. It takes no click, and it asks for no frame:
/// [`layer`] has the conversation drawn again while there is more to come.
///
/// The Winter theme keeps it when the falling snow is switched off.
fn resting(cx: &App, paint: impl Fn(Bounds<Pixels>, f32, &mut Window) + 'static) -> AnyElement {
    let lies = on() || (season() && cx.product().preset.is_winter());
    if !lies {
        return gpui::Empty.into_any_element();
    }
    let lying = lying(falling().map(|flurry| flurry.age().as_secs_f32()));
    div()
        .absolute()
        .inset_0()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| paint(bounds, lying, window),
            )
            .size_full(),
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

/// One flake's way down, over and over. Points are its top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Flake {
    /// Where it comes in, just above the top.
    from: (f32, f32),
    /// How far it goes until it is just below the foot.
    way: (f32, f32),
    /// How much of the way is behind it when the clock of the flakes is at 0.
    phase: f32,
    seconds: f32,
    /// Of its picture.
    size: f32,
    alpha: f32,
    /// With its six arms.
    arms: bool,
    /// How far the picture turns on the way.
    turn: f32,
}

impl Flake {
    /// Where it is and how far it has turned after `part` of its way.
    fn pose(&self, part: f32) -> (f32, f32, f32) {
        (
            self.from.0 + self.way.0 * part,
            self.from.1 + self.way.1 * part,
            self.turn * part,
        )
    }
}

/// A number from 0 to 1 that is always the same for the same `n`.
pub(crate) fn unit(n: u32) -> f32 {
    let mut n = n.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    n = (n ^ (n >> 15)).wrapping_mul(0x85eb_ca6b);
    n = (n ^ (n >> 13)).wrapping_mul(0xc2b2_ae35);
    ((n ^ (n >> 16)) >> 8) as f32 / (1 << 24) as f32
}

fn flakes(width: f32, height: f32) -> impl Iterator<Item = Flake> {
    let count = (width * height / 11_000.).clamp(18., 90.) as u32;
    (0..count).map(move |i| {
        let of = |what: u32| unit(i * 8 + what);
        // The near ones are larger, brighter and faster. More are far away.
        let near = of(0) * of(0);
        let arms = i % 6 == 3;
        // In whole steps: GPUI keeps a picture of every size.
        let size = if arms {
            10. + (near * 3.).round() * 2.
        } else {
            (3. + (near * 5.).round()) * ROOM
        };
        let side = if of(6) < 0.5 { -1. } else { 1. };
        // One wind for all of them, stronger on what is near.
        let aside = height * (0.05 + 0.1 * near + 0.08 * (of(3) - 0.5));
        let down = height + size;
        Flake {
            from: (of(2) * (width + aside.abs()) - aside.max(0.), -size),
            way: (aside, down),
            phase: of(1),
            seconds: down / (42. + 58. * near + 16. * of(4)),
            size,
            alpha: 0.25 + 0.5 * near,
            arms,
            // The small ones once or twice around, to sway from side to side.
            turn: if arms {
                (of(5) - 0.5) * 5.
            } else {
                side * std::f32::consts::TAU * (1. + of(5))
            },
        }
    })
}

/// The flakes as pictures that GPUI moves by its own clock.
///
/// That clock is at the same point of its round for everything, so a flake
/// that is to be elsewhere on its way needs two: one goes from there to beyond
/// the foot, the other comes from above to where the first began.
fn flakes_in(
    bounds: Bounds<Pixels>,
    ink: Hsla,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let (width, height) = (bounds.size.width.into(), bounds.size.height.into());
    if width < 40. || height < 40. {
        return Vec::new();
    }
    let mut drawn = Vec::new();
    for flake in flakes(width, height) {
        let area = size(px(flake.size), px(flake.size));
        // They stand in two opposite corners and are moved from there, so the
        // layer they share is as large as the ground.
        let corners = [
            (bounds.origin, flake.phase),
            (
                bounds.bottom_right() - point(area.width, area.height),
                flake.phase - 1.,
            ),
        ];
        for (corner, part) in corners {
            let pose = |part: f32| {
                let (x, y, turned) = flake.pose(part);
                let at: Point<Pixels> = bounds.origin + point(px(x), px(y));
                Transformation::translate(at - corner).with_rotation(radians(turned))
            };
            let picture = if flake.arms {
                svg().path("icons/snowflake.svg")
            } else {
                svg().data(DOT)
            };
            let mut picture = picture
                .size(area.width)
                .text_color(ink.opacity(flake.alpha))
                .with_timed_transformation(
                    TimedTransformation::new(Duration::from_secs_f32(flake.seconds))
                        .from(pose(part))
                        .to(pose(part + 1.))
                        .with_max_fps(FRAMES),
                )
                .into_any_element();
            picture.prepaint_as_root(corner, area.into(), window, cx);
            drawn.push(picture);
        }
    }
    drawn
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
        assert_eq!((sky_at(0.), sky_at(end)), (0., 0.));
        assert_eq!((sky_at(FILLS), sky_at(end - CLEARS)), (1., 1.));
    }

    #[test]
    fn a_flake_comes_from_above_and_leaves_below() {
        for (width, height) in [(300., 200.), (900., 700.), (2500., 1300.)] {
            let all: Vec<_> = flakes(width, height).collect();
            assert!((18..=90).contains(&all.len()));
            for flake in &all {
                let (left, top, _) = flake.pose(0.);
                assert!(top <= -flake.size, "{flake:?}");
                assert!(flake.pose(1.).1 >= height, "{flake:?}");
                assert!(
                    left <= width && flake.pose(1.).0 >= -flake.size,
                    "{flake:?}"
                );
                assert!(flake.seconds > 1. && (0. ..=0.75).contains(&flake.alpha));
            }
            // Every size is a picture that is kept.
            let mut sizes: Vec<_> = all.iter().map(|f| (f.size as u32, f.arms)).collect();
            sizes.sort_unstable();
            sizes.dedup();
            assert!(sizes.len() <= 10, "{sizes:?}");
        }
    }

    #[test]
    fn a_flurry_is_mostly_moved_and_seldom_drawn() {
        let (mut t, mut drawn) = (0., 0);
        while t < FLURRY.as_secs_f32() {
            t += next_look(t);
            drawn += 1;
        }
        // At thirty a second it was six hundred.
        assert!(drawn <= 90, "{drawn}");
    }

    #[test]
    fn behind_another_window_the_sky_clears_softly() {
        let after = |age: u64, lasts: bool| {
            let mut flurry = Flurry {
                began: Instant::now(),
                skipped: Duration::from_secs(age),
                number: 1,
                lasts,
            };
            let before = flurry.age().as_secs();
            flurry.clear();
            assert!(!flurry.lasts);
            (before, flurry.age().as_secs())
        };
        assert_eq!((after(0, false), after(5, false)), ((0, 17), (5, 17)));
        // Already clearing, or over: not a moment longer.
        assert_eq!((after(19, false), after(30, false)), ((19, 19), (30, 30)));
        // Snow that lasts is at its fullest after an hour, and clears too.
        assert_eq!(after(3600, true), (17, 17));
        assert_eq!(sky_at(full().as_secs_f32()), 1.);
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
