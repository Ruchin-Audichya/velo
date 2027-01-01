//! "Twelve Grapes", the name 2.0 went out with: a clock face with a grape at
//! every hour, for whoever presses the version in Settings → About seven
//! times. At midnight on New Year's Eve, Spain and much of Latin America eat
//! one grape at each stroke of the clock.
//!
//! It is kept nowhere and tells nobody. The strokes are the only timer. It
//! ends with the twelfth, and closing the card ends it before that.
use super::*;
use crate::{
    components::parts,
    motion,
    theme::liquid_glass::{Surface, glass_panel},
    views::CONTRIBUTORS,
};
use gpui::{BoxShadow, PathBuilder, point};
use gpui_component::{ActiveTheme as _, FocusTrapElement as _, Icon, IconName};
use std::time::Duration;

/// A name, so it is the same in every language.
const NAME: &str = "Twelve Grapes";
const GRAPES: usize = 12;
/// How often the version is pressed before anything happens.
const PRESSES: u8 = 7;
/// From one stroke to the next.
const STROKE: Duration = Duration::from_millis(220);
/// The skin of a grape, and the light on it. No theme has a grape in it.
const VIOLET: u32 = 0x7c3aed;
const SHINE: u32 = 0xddd6fe;

pub(super) struct Grapes {
    presses: u8,
    /// How many are lit, while the card is up.
    lit: Option<usize>,
    /// The version. It has the keyboard again when the card closes.
    version: FocusHandle,
    /// The card closed, and the version has not been given the keyboard yet.
    give_back: bool,
    /// Dropped with the card, and with it the strokes that were still to come.
    strokes: Option<gpui::Task<()>>,
}

impl Grapes {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            presses: 0,
            lit: None,
            version: cx.focus_handle(),
            give_back: false,
            strokes: None,
        }
    }

    /// The version again, once, if the card has just closed over it.
    pub(super) fn focus_after(&mut self) -> Option<FocusHandle> {
        std::mem::take(&mut self.give_back).then(|| self.version.clone())
    }
}

impl WhatsAppApp {
    pub(crate) fn version_focus(&self) -> &FocusHandle {
        &self.grapes.version
    }

    /// The version was clicked, or pressed with Enter or Space.
    pub(crate) fn press_version(&mut self, cx: &mut Context<Self>) {
        if self.grapes.lit.is_some() {
            return;
        }
        self.grapes.presses += 1;
        if self.grapes.presses >= PRESSES {
            self.grapes.presses = 0;
            self.open_grapes(cx);
        }
    }

    pub(super) fn open_grapes(&mut self, cx: &mut Context<Self>) {
        self.grapes.give_back = false;
        if cx.reduce_motion() || !motion::continuous(motion::level()) {
            self.grapes.lit = Some(GRAPES);
        } else {
            self.grapes.lit = Some(0);
            self.grapes.strokes = Some(cx.spawn(async move |app: WeakEntity<Self>, cx| {
                for lit in 1..=GRAPES {
                    cx.background_executor().timer(STROKE).await;
                    let there = app.update(cx, |app, cx| {
                        app.grapes.lit = Some(lit);
                        cx.notify();
                    });
                    if there.is_err() {
                        return;
                    }
                }
            }));
        }
        cx.notify();
    }

    pub(super) fn close_grapes(&mut self, cx: &mut Context<Self>) -> bool {
        self.grapes.strokes = None;
        if self.grapes.lit.take().is_none() {
            return false;
        }
        self.grapes.give_back = true;
        cx.notify();
        true
    }

    /// The page with the version was left: the card goes, and the presses are
    /// counted from the start again.
    pub(super) fn leave_grapes(&mut self) {
        self.grapes.presses = 0;
        self.grapes.lit = None;
        self.grapes.give_back = false;
        self.grapes.strokes = None;
    }

    pub(super) fn grapes_lit(&self, cx: &App) -> Option<usize> {
        self.grapes.lit.filter(|_| {
            self.settings(cx)
                .is_some_and(|settings| settings.section == SettingsSection::About)
        })
    }
}

/// Where the grape of a stroke is from the middle, in parts of the radius:
/// the first at one o'clock and the last at twelve.
fn place(stroke: usize) -> (f32, f32) {
    let turn = stroke as f32 / GRAPES as f32 * std::f32::consts::TAU;
    (turn.sin(), -turn.cos())
}

fn dial(lit: usize, cx: &App) -> impl IntoElement + use<> {
    let m = cx.product().metrics;
    let t = cx.theme();
    let (face, grape) = (m.scaled(236.), m.scaled(32.));
    let ring = m.scaled(92.);
    let violet = gpui::Hsla::from(gpui::rgb(VIOLET));
    let hand = t.foreground.opacity(0.7);
    let (reach, thick) = (m.scaled(58.), m.scaled(3.));
    let grapes = (1..=GRAPES).map(move |stroke| {
        let (x, y) = place(stroke);
        let on = stroke <= lit;
        div()
            .absolute()
            .left(face / 2. + ring * x - grape / 2.)
            .top(face / 2. + ring * y - grape / 2.)
            .size(grape)
            .rounded_full()
            .border_1()
            .border_color(violet.opacity(if on { 1. } else { 0.4 }))
            .bg(violet.opacity(if on { 1. } else { 0.12 }))
            .when(on, |el| {
                el.shadow(vec![
                    BoxShadow::new(gpui::px(0.), gpui::px(0.), violet.opacity(0.55))
                        .blur_radius(grape / 3.),
                ])
                .child(
                    div()
                        .absolute()
                        .left(grape * 0.2)
                        .top(grape * 0.16)
                        .size(grape * 0.26)
                        .rounded_full()
                        .bg(gpui::rgb(SHINE)),
                )
            })
    });
    div()
        .id("grapes-dial")
        .debug_selector(|| "grapes-dial".into())
        .role(gpui::Role::Image)
        .aria_label(crate::tr!(GrapesDial))
        .relative()
        .flex_shrink_0()
        .size(face)
        .rounded_full()
        .bg(t.background)
        .border_1()
        .border_color(t.border)
        // One hand, at the grape of this stroke.
        .child(
            gpui::canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    let (x, y) = place(lit);
                    let middle = bounds.center();
                    let mut path = PathBuilder::stroke(thick);
                    path.move_to(middle);
                    path.line_to(point(middle.x + reach * x, middle.y + reach * y));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, hand);
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .left(face / 2. - thick * 2.)
                .top(face / 2. - thick * 2.)
                .size(thick * 4.)
                .rounded_full()
                .bg(t.foreground),
        )
        .children(grapes)
}

pub(super) fn render(
    lit: usize,
    app: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let m = cx.product().metrics;
    let t = cx.theme();
    let (escape, outside) = (app.clone(), app.clone());
    let words = div()
        .w_full()
        // As tall as the words, so the card does not grow when they come.
        .min_h(m.scaled(112.))
        .flex()
        .flex_shrink_0()
        .flex_col()
        .items_center()
        .gap(m.space_sm())
        .text_center()
        .when(lit >= GRAPES, |el| {
            el.debug_selector(|| "grapes-words".into())
                .child(
                    div()
                        .text_size(m.text_title())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(NAME),
                )
                .child(
                    div()
                        .text_size(m.text_body())
                        .child(crate::tr!(GrapesThanks)),
                )
                .child(
                    div()
                        .text_size(m.text_small())
                        .text_color(t.muted_foreground)
                        .child(CONTRIBUTORS.join(" · ")),
                )
        });
    let card = div()
        .id("twelve-grapes")
        .debug_selector(|| "twelve-grapes".into())
        .role(gpui::Role::Dialog)
        .aria_label(NAME)
        .relative()
        .w_full()
        .max_w(m.scaled(400.))
        .max_h_full()
        .rounded(m.radius_xl())
        .bg(t.sidebar)
        .border_1()
        .border_color(t.border)
        .flex()
        .flex_col()
        .text_color(t.foreground)
        .occlude()
        .child(
            div()
                .id("grapes-page")
                .w_full()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .items_center()
                .gap(m.space_xl())
                .p(m.space_xxl())
                // A clock runs the same way round in every language.
                .child(gpui::left_to_right(dial(lit, cx)))
                .child(words),
        )
        .child(
            div()
                .absolute()
                .top(m.space_md())
                .right(m.space_md())
                .child(
                    parts::icon_button(
                        "grapes-close",
                        Icon::new(IconName::Close).size(m.icon_small()),
                        crate::tr!(Close),
                        m.icon_button(),
                    )
                    .debug_selector(|| "grapes-close".into())
                    .tab_stop(true)
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        app.update(cx, |app, cx| app.close_grapes(cx));
                    }),
                ),
        );
    div()
        .id("grapes-modal")
        .track_focus(focus)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(m.space_lg())
        .bg(parts::scrim(cx).opacity(0.58))
        .occlude()
        .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            outside.update(cx, |app, cx| app.close_grapes(cx));
        })
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_action(move |_: &CloseOverlay, _, cx| {
            cx.stop_propagation();
            escape.update(cx, |app, cx| app.close_grapes(cx));
        })
        .child(
            glass_panel(card, Surface::Popover, cx)
                // Not a press beside the card.
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()),
        )
        .focus_trap("grapes-trap", focus)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, VisualTestContext};
    use std::{cell::Cell, rc::Rc};

    /// Settings → About, over made-up chats.
    fn about(clock: &mut gpui::TestAppContext) -> (VisualTestContext, Entity<WhatsAppApp>) {
        let (mut cx, app) = super::super::body::tests::connected_app_fixture(clock);
        open_about(&mut cx, &app);
        (cx, app)
    }

    fn open_about(cx: &mut VisualTestContext, app: &Entity<WhatsAppApp>) {
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.open_settings(window, cx);
                app.set_settings_section(SettingsSection::About, cx);
            });
        });
        settle(cx);
    }

    fn settle(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
    }

    fn lit(cx: &VisualTestContext, app: &Entity<WhatsAppApp>) -> Option<usize> {
        cx.read(|cx| app.read(cx).grapes_lit(cx))
    }

    fn click(cx: &mut VisualTestContext, times: usize) {
        for _ in 0..times {
            let version = cx.debug_bounds("about-version").expect("the version");
            cx.simulate_click(version.center(), Modifiers::default());
            settle(cx);
        }
    }

    fn key(cx: &mut VisualTestContext, name: &'static str) {
        let keystroke = Keystroke::parse(name).unwrap();
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(KeyUpEvent { keystroke });
        settle(cx);
    }

    fn version_has_the_keyboard(cx: &mut VisualTestContext, app: &Entity<WhatsAppApp>) -> bool {
        cx.update(|window, cx| app.read(cx).version_focus().is_focused(window))
    }

    #[gpui::test]
    fn seven_clicks_open_it_and_six_do_not(clock: &mut gpui::TestAppContext) {
        let (mut cx, app) = about(clock);
        click(&mut cx, 6);
        assert_eq!(lit(&cx, &app), None);
        assert!(cx.debug_bounds("twelve-grapes").is_none());
        click(&mut cx, 1);
        assert_eq!(lit(&cx, &app), Some(0));
        assert!(cx.debug_bounds("twelve-grapes").is_some());
    }

    #[gpui::test]
    fn enter_and_space_count_like_clicks(clock: &mut gpui::TestAppContext) {
        let (mut cx, app) = about(clock);
        cx.update(|window, cx| {
            let version = app.read(cx).version_focus().clone();
            window.focus(&version, cx);
        });
        settle(&mut cx);
        for name in ["enter", "space", "enter", "space", "enter", "space"] {
            key(&mut cx, name);
        }
        assert_eq!(lit(&cx, &app), None);
        key(&mut cx, "enter");
        assert_eq!(lit(&cx, &app), Some(0));
    }

    #[gpui::test]
    fn leaving_the_page_starts_the_count_again(clock: &mut gpui::TestAppContext) {
        let (mut cx, app) = about(clock);
        click(&mut cx, 6);
        cx.update(|_, cx| app.update(cx, |app, cx| app.close_settings(cx)));
        open_about(&mut cx, &app);
        click(&mut cx, 6);
        assert_eq!(lit(&cx, &app), None);
        // Another page of Settings, and back.
        for section in [SettingsSection::General, SettingsSection::About] {
            cx.update(|_, cx| app.update(cx, |app, cx| app.set_settings_section(section, cx)));
            settle(&mut cx);
        }
        click(&mut cx, 6);
        assert_eq!(lit(&cx, &app), None);
        click(&mut cx, 1);
        assert_eq!(lit(&cx, &app), Some(0));
    }

    #[gpui::test]
    fn one_grape_at_each_stroke_and_nothing_after_the_twelfth(clock: &mut gpui::TestAppContext) {
        let (mut cx, app) = about(clock);
        click(&mut cx, 7);
        let notified = Rc::new(Cell::new(0));
        let _watch = cx.update(|_, cx| {
            let notified = notified.clone();
            cx.observe(&app, move |_, _| notified.set(notified.get() + 1))
        });
        for stroke in 1..=GRAPES {
            assert!(cx.debug_bounds("grapes-words").is_none());
            clock.background_executor.advance_clock(STROKE);
            settle(&mut cx);
            assert_eq!(lit(&cx, &app), Some(stroke));
        }
        assert!(cx.debug_bounds("grapes-words").is_some());
        let last = notified.get();
        assert!(last >= GRAPES);
        let done = |cx: &gpui::App| app.read(cx).grapes.strokes.as_ref().unwrap().is_ready();
        assert!(cx.read(done), "the strokes are over");
        clock
            .background_executor
            .advance_clock(Duration::from_secs(60));
        cx.run_until_parked();
        assert_eq!(notified.get(), last, "nothing draws it again");
    }

    #[gpui::test]
    fn with_reduced_motion_all_are_lit_at_once(clock: &mut gpui::TestAppContext) {
        let (mut cx, app) = about(clock);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        click(&mut cx, 7);
        assert_eq!(lit(&cx, &app), Some(GRAPES));
        assert!(cx.debug_bounds("grapes-words").is_some());
        assert!(cx.read(|cx| app.read(cx).grapes.strokes.is_none()));
    }

    #[gpui::test]
    fn escape_closes_only_the_card_and_the_version_has_the_keyboard(
        clock: &mut gpui::TestAppContext,
    ) {
        let (mut cx, app) = about(clock);
        for way in ["escape", "button", "beside"] {
            click(&mut cx, 7);
            assert!(!version_has_the_keyboard(&mut cx, &app));
            match way {
                "escape" => cx.simulate_keystrokes("escape"),
                "button" => {
                    let close = cx.debug_bounds("grapes-close").expect("Close");
                    cx.simulate_click(close.center(), Modifiers::default());
                }
                _ => cx.simulate_click(point(gpui::px(8.), gpui::px(400.)), Modifiers::default()),
            }
            settle(&mut cx);
            assert_eq!(lit(&cx, &app), None, "{way}");
            assert!(cx.read(|cx| app.read(cx).showing_settings(cx)), "{way}");
            assert!(version_has_the_keyboard(&mut cx, &app), "{way}");
            // The strokes that were to come do not.
            assert!(cx.read(|cx| app.read(cx).grapes.strokes.is_none()));
            clock.background_executor.advance_clock(STROKE * 20);
            settle(&mut cx);
            assert_eq!(lit(&cx, &app), None, "{way}");
        }
        // The next one is for Settings.
        cx.simulate_keystrokes("escape");
        settle(&mut cx);
        assert!(!cx.read(|cx| app.read(cx).showing_settings(cx)));
    }

    #[test]
    fn the_last_stroke_is_at_twelve() {
        let near = |stroke, (x, y): (f32, f32)| {
            let at = place(stroke);
            assert!((at.0 - x).abs() < 1e-5 && (at.1 - y).abs() < 1e-5, "{at:?}");
        };
        near(3, (1., 0.));
        near(6, (0., 1.));
        near(9, (-1., 0.));
        near(12, (0., -1.));
        assert_eq!(
            CONTRIBUTORS.iter().filter(|name| name.is_empty()).count(),
            0
        );
    }
}
