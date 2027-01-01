//! Somebody calling: a card that shakes with the ringing, and the buttons
//! under it, which hold still so that they can be pressed.
//!
//! The two kinds are told apart from across the room. A voice call is a
//! person beside their name; a video call is the person filling the card.

use super::*;
use gpui::{linear_color_stop, linear_gradient, white};

/// One ring is two short trills and a rest, as long as Velo's ringtones take.
const RING: u64 = 2_600;
const TRILLS: [(u64, u64); 2] = [(0, 430), (480, 880)];
/// How far the card goes to either side.
const SWING: f32 = 4.;
/// How long an answer in words stays before the card goes.
const READ: u64 = 1_600;
const BUTTON: f32 = 44.;
const FACE: f32 = 84.;
const VIDEO_HEIGHT: f32 = 330.;
const DECLINE: u32 = 0xe5484d;
const ACCEPT: u32 = 0x1fa855;

/// How large the pictures are, in pixels: the voice card's, and the video's.
pub const FACE_PIXELS: (u32, u32) = (168, 168);
pub const POSTER_PIXELS: (u32, u32) = (752, 660);

/// A call for a card to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub id: String,
    /// Who it is from, as the app names a chat.
    pub chat: String,
    pub name: String,
    /// Whose call it is, when there is more than one account.
    pub account: Option<String>,
    pub video: bool,
    /// Velo's window shows this call itself while it is in front.
    pub shown: bool,
    /// There is a chat for an answer in words.
    pub replies: bool,
}

impl Call {
    /// What the card is called among the things laid out, so that it is not
    /// taken for a message card of the same chat.
    fn place(&self) -> String {
        format!("call:{}", self.id)
    }
}

/// A call's card.
#[derive(Clone)]
pub(super) struct Ringing {
    call: Call,
    born: u64,
    /// When the ringtone started, which the shaking keeps time with.
    beat: u64,
    leaving: Option<u64>,
    /// The answer in words, and when it went out.
    answer: Option<(String, u64)>,
    failed: bool,
    face: Option<Photo>,
    poster: Option<Photo>,
}

impl Ringing {
    /// Where the ringing has the card, from -1 to 1.
    fn swing(&self, now: u64) -> f32 {
        if self.leaving.is_some() || self.answer.is_some() {
            return 0.;
        }
        swing(now.saturating_sub(self.beat))
    }
}

/// Twelve and a half times a second to and fro, growing and dying down.
fn swing(since: u64) -> f32 {
    use std::f32::consts::PI;
    let at = since % RING;
    TRILLS
        .iter()
        .find(|(from, to)| (*from..*to).contains(&at))
        .map_or(0., |(from, to)| {
            let into = (at - from) as f32;
            (into * 0.025 * PI).sin() * (into / (to - from) as f32 * PI).sin().sqrt()
        })
}

impl Cards {
    /// Show a call, or follow what changed about one already here.
    pub fn ring(&mut self, call: Call, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now();
        if let Some(known) = self
            .calls
            .iter_mut()
            .find(|known| known.call.id == call.id && known.leaving.is_none())
        {
            known.call = call;
        } else {
            self.greet(window, cx);
            self.calls.push(Ringing {
                call,
                born: now,
                beat: now,
                leaving: None,
                answer: None,
                failed: false,
                face: None,
                poster: None,
            });
        }
        self.wake.notify_one();
        desktop::set_visible(true);
        cx.notify();
    }

    /// The call is over, answered or not.
    pub fn over(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now();
        let place = self.calls.iter_mut().find(|call| call.call.id == id);
        // An answer in words ends the call, and is still there to be read.
        let place = place.filter(|call| call.answer.is_none()).map(|call| {
            call.leaving.get_or_insert(now);
            call.call.place()
        });
        if place.is_some() && place == self.replying {
            self.stop_replying(window, cx);
        }
        cx.notify();
    }

    /// The ringtone starts now.
    pub fn in_time(&mut self, id: &str) {
        let now = self.now();
        if let Some(call) = self.calls.iter_mut().find(|call| call.call.id == id) {
            call.beat = now;
        }
    }

    pub fn pictured(&mut self, id: &str, face: Photo, poster: Photo, cx: &mut Context<Self>) {
        if let Some(call) = self.calls.iter_mut().find(|call| call.call.id == id) {
            call.face = Some(face);
            call.poster = Some(poster);
            cx.notify();
        }
    }

    fn call_at(&self, place: &str) -> Option<&Ringing> {
        self.calls
            .iter()
            .find(|call| call.leaving.is_none() && call.call.place() == place)
    }

    pub(super) fn rings_at(&self, place: &str) -> bool {
        self.call_at(place).is_some()
    }

    /// The calls to draw: not those the window in front already shows.
    fn calls_here(&self) -> impl Iterator<Item = &Ringing> {
        self.calls
            .iter()
            .filter(|call| !(call.call.shown && self.in_front))
    }

    /// Answers whether something changed, or is moving.
    pub(super) fn tick_calls(&mut self, now: u64, cx: &App) -> bool {
        if self.calls.is_empty() {
            return false;
        }
        let animate = moves(cx);
        let before = self.calls.len();
        for call in &mut self.calls {
            if call.answer.as_ref().is_some_and(|(_, at)| now >= at + READ) {
                call.leaving.get_or_insert(now);
            }
        }
        let fade = if animate { GO } else { 0 };
        self.calls
            .retain(|call| call.leaving.is_none_or(|at| now < at + fade));
        let in_front = cx.active_window() == Some(self.home.window);
        let mut changed = std::mem::replace(&mut self.in_front, in_front) != in_front;
        changed |= self.calls.len() != before;
        if self.calls_here().next().is_some() {
            desktop::set_visible(true);
        }
        changed || animate && self.calls_moving(now)
    }

    /// Whether the next frame of a call's card is another one. Looks a little
    /// ahead, so that a trill does not begin late.
    pub(super) fn calls_moving(&self, now: u64) -> bool {
        self.calls_here().any(|call| {
            let trill = |at: u64| {
                let at = at.saturating_sub(call.beat) % RING;
                TRILLS.iter().any(|(from, to)| (*from..=*to).contains(&at))
            };
            now < call.born + COME
                || call.leaving.is_some()
                || call.answer.is_none() && (trill(now) || trill(now + 50))
        })
    }

    /// Send what was typed to the caller, and turn the call down once it is
    /// on its way. The words stay in the field if they could not go out.
    pub(super) fn answer_in_words(&mut self, place: &str, text: String, cx: &mut Context<Self>) {
        let Some(call) = self.call_at(place).map(|call| call.call.clone()) else {
            return;
        };
        let window = desktop_window(cx);
        self.ask(cx, move |app, cx| {
            let sent = app.answer_call_in_words(&call.id, &call.chat, &text, cx);
            cx.defer(move |cx| {
                let Some(window) = window else { return };
                let _ = window.update(cx, |this, window, cx| {
                    let now = this.now();
                    let ringing = this.calls.iter_mut().find(|c| c.call.id == call.id);
                    if let Some(ringing) = ringing {
                        ringing.failed = !sent;
                        ringing.answer = sent.then_some((text, now));
                    }
                    if sent {
                        this.stop_replying(window, cx);
                    }
                    cx.notify();
                });
            });
        });
    }

    /// Take a card down, and say what to do about its call.
    fn settle(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut WhatsAppApp, &Call, &mut Context<WhatsAppApp>) + 'static,
    ) {
        let Some(call) = self.calls.iter().find(|call| call.call.id == id) else {
            return;
        };
        let call = call.call.clone();
        self.over(id, window, cx);
        self.ask(cx, move |app, cx| act(app, &call, cx));
    }

    /// Go on with the call Velo is on, until the app has it back.
    pub fn host_call(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.greet(window, cx);
        if self.watching.is_none()
            && let Some(app) = self.home.app.upgrade()
        {
            self.watching = Some(WhatsAppApp::watch_call(&app, cx));
        }
        self.hosting = true;
        self.wake.notify_one();
        desktop::set_visible(true);
        cx.notify();
    }

    /// The card of the call Velo is on, the same as in its window.
    pub(super) fn live_call(&self, ink: &Ink, cx: &App) -> Option<AnyElement> {
        let app = self.home.app.upgrade()?;
        let state = app.read(cx);
        if !self.hosting || !state.call_is_in_the_corner(cx) {
            return None;
        }
        let setting = crate::components::call_card::Setting {
            metrics: ink.m,
            desktop: true,
            above: true,
            mark: &|corners| Some(self.mark("call", true, false, Some((corners, 1.)))),
        };
        crate::components::call_card::render_call(state, &app, setting, cx)
    }

    /// Bring Velo forward for a call. An answer to it does not: the call goes
    /// on in the corner, where it was answered, if it may be there.
    fn come_to(&mut self, id: &str, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(call) = self.calls.iter().find(|call| call.call.id == id) else {
            return;
        };
        let (call, home) = (call.call.clone(), self.home.clone());
        self.over(id, window, cx);
        cx.defer(move |cx| {
            let stay = accept && crate::own_notification::may_host(cx);
            let act = move |app: &mut WhatsAppApp, window: &mut Window, cx: &mut Context<_>| {
                app.come_to_call(&call.id, &call.chat, accept, window, cx);
            };
            if stay {
                home.behind(cx, act);
            } else {
                home.forward(cx, act);
            }
        });
    }

    /// Every call that is ringing, the newest nearest to the corner.
    pub(super) fn call_cards(&self, ink: &Ink, now: u64, cx: &mut Context<Self>) -> Vec<Div> {
        let animate = moves(cx);
        let calls: Vec<_> = self.calls_here().cloned().collect();
        calls
            .iter()
            .map(|call| {
                let (alpha, down) = if animate {
                    let here = eased(call.born, now, COME);
                    let gone = call.leaving.map_or(0., |at| eased(at, now, GO));
                    (here * (1. - gone), TRAVEL * (1. - here + gone))
                } else {
                    (1., 0.)
                };
                let swing = if animate { call.swing(now) } else { 0. };
                div()
                    .relative()
                    .top(ink.u(down))
                    .opacity(alpha)
                    .flex()
                    .flex_col()
                    .gap(ink.u(10.))
                    .child(self.call_card(ink, call, swing, alpha, cx))
                    .child(self.call_foot(ink, call, alpha, now, cx))
            })
            .collect()
    }

    fn call_card(
        &self,
        ink: &Ink,
        ringing: &Ringing,
        swing: f32,
        alpha: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let place = ringing.call.place();
        let round = [ink.u(26.); 4];
        let id = ringing.call.id.clone();
        let inside = if ringing.call.video {
            self.video_card(ink, ringing, cx)
        } else {
            self.voice_card(ink, ringing, cx)
        };
        // What Windows and the shadow get holds still, with room for the
        // swing at the sides. A shape that changed with every frame would
        // have the window cut anew each time.
        div()
            .relative()
            .child(self.mark_with_room(&place, round, alpha, ink.u(SWING)))
            .child(
                inside
                    .id(SharedString::from(place))
                    .relative()
                    .left(ink.u(swing * SWING))
                    .rounded(round[0])
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.come_to(&id, false, window, cx);
                    })),
            )
    }

    /// "Voice call", whose it is, or that the words did not go out.
    fn call_line(&self, ink: &Ink, ringing: &Ringing, quiet: Hsla, account: bool) -> Div {
        let call = &ringing.call;
        let mut line = if call.video {
            crate::tr!(VideoCall).to_owned()
        } else {
            crate::tr!(VoiceCall).to_owned()
        };
        if account && let Some(account) = &call.account {
            line = format!("{line} · {account}");
        }
        if ringing.failed {
            line = crate::tr!(NotSent).to_owned();
        }
        div()
            .truncate()
            .text_size(ink.u(15.))
            .line_height(ink.u(21.))
            .text_color(if ringing.failed { ink.danger } else { quiet })
            .child(line)
    }

    fn hush_button(
        &self,
        ink: &Ink,
        call: &Call,
        colour: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = call.id.clone();
        let hover = colour.opacity(0.14);
        div()
            .id("hush")
            .flex_none()
            .size(ink.u(28.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(colour)
            .hover(move |style| style.bg(hover))
            .cursor_pointer()
            .occlude()
            .child(Icon::new(IconName::Close).with_size(ink.u(16.)))
            // Quiet here. The caller goes on hearing it ring.
            .on_click(cx.listener(move |this, _, window, cx| {
                this.settle(&id, window, cx, |app, call, cx| {
                    app.hush_call(&call.id, &call.chat, cx);
                });
            }))
            .into_any_element()
    }

    fn voice_card(&self, ink: &Ink, ringing: &Ringing, cx: &mut Context<Self>) -> Div {
        let call = &ringing.call;
        let size = ink.u(FACE);
        let face = match &ringing.face {
            Some(face) => img(face.0.source(false))
                .flex_none()
                .size(size)
                .rounded_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => {
                let key = self
                    .app(cx)
                    .and_then(|app| app.notified_picture(&call.chat));
                Avatar::new(call.chat.clone(), &call.name, size)
                    .picture(key, None)
                    .into_any_element()
            }
        };
        div()
            .bg(ink.ground)
            .border_1()
            .border_color(ink.edge)
            .p(ink.u(16.))
            .flex()
            .items_center()
            .gap(ink.u(18.))
            .child(face)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(ink.u(21.))
                            .line_height(ink.u(28.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ink.strong)
                            .child(call.name.clone()),
                    )
                    .child(self.call_line(ink, ringing, ink.quiet, true)),
            )
            .child(
                div()
                    .self_start()
                    .mr(-ink.u(4.))
                    .mt(-ink.u(4.))
                    .child(self.hush_button(ink, call, ink.quiet, cx)),
            )
    }

    fn video_card(&self, ink: &Ink, ringing: &Ringing, cx: &mut Context<Self>) -> Div {
        let call = &ringing.call;
        let round = ink.u(26.);
        let fill = || div().absolute().top_0().left_0().size_full().rounded(round);
        let small = || {
            let app = self.app(cx)?;
            crate::session::get_avatar_image(&app.notified_picture(&call.chat)?)
        };
        let picture = ringing
            .poster
            .as_ref()
            .map(|poster| poster.0.source(false))
            .or_else(small);
        let ground = match picture {
            Some(picture) => fill().bg(ink.raised).child(
                img(picture)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(round)
                    .object_fit(ObjectFit::Cover),
            ),
            // Nobody to look at: their colour, and the letter of their name.
            None => fill()
                .bg(gpui::black().blend(cx.product().speaker(&call.chat).opacity(0.72)))
                .flex()
                .items_center()
                .justify_center()
                .text_size(ink.u(140.))
                .line_height(ink.u(150.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(white().opacity(0.92))
                .child(crate::utils::first_letter(&call.name)),
        };
        // The words are white on any picture.
        let dark = |amount: f32| linear_color_stop(gpui::black().opacity(amount), 0.);
        let clear = linear_color_stop(gpui::black().opacity(0.), 1.);
        let shade = |height: f32| div().absolute().left_0().w_full().h(ink.u(height));
        div()
            .h(ink.u(VIDEO_HEIGHT))
            .child(ground)
            .child(
                shade(84.)
                    .top_0()
                    .rounded_t(round)
                    .bg(linear_gradient(180., dark(0.5), clear)),
            )
            .child(shade(150.).bottom_0().rounded_b(round).bg(linear_gradient(
                0.,
                dark(0.78),
                clear,
            )))
            .child(fill().border_1().border_color(white().opacity(0.14)))
            .child(
                div()
                    .absolute()
                    .top(ink.u(12.))
                    .left(ink.u(18.))
                    .right(ink.u(12.))
                    .flex()
                    .items_center()
                    .gap(ink.u(8.))
                    .text_color(white().opacity(0.92))
                    .text_size(ink.u(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .children(call.account.clone()),
                    )
                    .child(logo(ink.u(17.), cx))
                    .child(self.hush_button(ink, call, white(), cx)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(ink.u(15.))
                    .left(ink.u(18.))
                    .right(ink.u(18.))
                    .child(
                        div()
                            .truncate()
                            .text_size(ink.u(20.))
                            .line_height(ink.u(27.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(white())
                            .child(call.name.clone()),
                    )
                    .child(self.call_line(ink, ringing, white().opacity(0.86), false)),
            )
    }

    fn call_foot(
        &self,
        ink: &Ink,
        ringing: &Ringing,
        alpha: f32,
        now: u64,
        cx: &mut Context<Self>,
    ) -> Div {
        if let Some((text, at)) = &ringing.answer {
            return self.mine(ink, &ringing.call.place(), text, true, *at, alpha, now, cx);
        }
        let call = &ringing.call;
        let place = call.place();
        let button = |name: &'static str, colour: u32, icon: Icon| {
            let ground: Hsla = gpui::rgb(colour).into();
            let hover = ground.blend(white().opacity(0.14));
            self.piece(
                ink,
                &place,
                true,
                false,
                [BUTTON / 2.; 4],
                ground,
                None,
                alpha,
            )
            .flex_none()
            .size(ink.u(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .text_color(white())
            .child(icon.with_size(ink.u(20.)))
            .id(name)
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
        };
        let writing = self.replying.as_deref() == Some(place.as_str());
        let has_words = writing && !self.words(cx).is_empty();
        let field = if call.replies {
            self.field(ink, &place, BUTTON, alpha, cx)
        } else {
            div().flex_1()
        };
        let (refused, accepted) = (call.id.clone(), call.id.clone());
        div()
            .flex()
            .items_center()
            .gap(ink.u(10.))
            .child(field)
            .when(has_words, |el| {
                el.child(self.send_button(ink, &place, BUTTON, alpha, cx))
            })
            .child(
                button(
                    "decline",
                    DECLINE,
                    // The handset, put down.
                    Icon::from(ProductIcon::Phone).rotate(gpui::radians(2.356)),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.settle(&refused, window, cx, |app, call, cx| {
                        app.refuse_call(&call.id, &call.chat, cx);
                    });
                })),
            )
            .child({
                let icon = if call.video {
                    ProductIcon::Video
                } else {
                    ProductIcon::Phone
                };
                button("accept", ACCEPT, Icon::from(icon)).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.come_to(&accepted, true, window, cx);
                    },
                ))
            })
    }
}

/// The window the cards are in.
fn desktop_window(cx: &App) -> Option<WindowHandle<Cards>> {
    cx.try_global::<Notifications>()?
        .open
        .map(|(cards, _)| cards)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_shakes_twice_and_rests_with_every_ring() {
        let moves = |range: std::ops::Range<u64>| range.map(swing).any(|at| at.abs() > 0.5);
        for ring in [0, RING, RING * 7] {
            assert!(moves(ring..ring + 430));
            assert!(moves(ring + 480..ring + 880));
            assert!((ring + 880..ring + RING).all(|at| swing(at) == 0.));
        }
        assert!((0..RING).all(|at| swing(at).abs() <= 1.));
        // To both sides, and from the middle back to the middle.
        assert!((0..430).any(|at| swing(at) < -0.5) && (0..430).any(|at| swing(at) > 0.5));
        assert!(swing(0).abs() < 0.01 && swing(429).abs() < 0.2);
    }

    /// The shaking has to come round when the ringtone does.
    #[test]
    fn a_ring_is_as_long_as_the_ringtones_take() {
        assert_eq!(
            RING,
            (velo_audio::devices::RING_CYCLE * 1000.).round() as u64
        );
    }
}
