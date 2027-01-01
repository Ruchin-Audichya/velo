//! Drawing the stack, and what a click or a key does to it.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, BoxShadow, Context, Div, Entity, FontWeight,
    HighlightStyle, Hsla, InteractiveElement as _, IntoElement, MouseButton, ObjectFit,
    ParentElement as _, Pixels, Point, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, StyledText, Window, WindowHandle, canvas, div, img, point, px,
};
use gpui_component::input::{Escape, InputEvent, InputState};
use gpui_component::{ActiveTheme as _, Icon, IconName, Sizable as _};
use wacore::time::Instant;

use super::desktop::{self, Piece};
use super::stack::{Answer, Attention, Bubble, Card, Message, Person, Photo, Pile, Stack};
use super::{Home, Notifications};
use crate::app::WhatsAppApp;
use crate::components::{Avatar, ProductIcon, emoji_symbol};
use crate::theme::{ActiveProductTheme as _, Metrics};

mod call;
use call::Ringing;
pub use call::{Call, FACE_PIXELS, POSTER_PIXELS};

const COME: u64 = 180;
const GO: u64 = 120;
const TRAVEL: f32 = 8.;
/// How many of the quick reactions are on a card.
const EMOJI: usize = 3;
/// Card, the space to the screen's edges, and room for the shadow.
const CARD: f32 = 376.;
const EDGE: f32 = 12.;
const SHADOW_ROOM: f32 = 30.;
/// How high a photo is for its width.
pub const PHOTO_SHAPE: f32 = 0.555;

/// Something laid out: a piece of the window, or a place on a piece.
struct Spot {
    chat: String,
    controls: bool,
    bounds: Bounds<Pixels>,
    /// `None` for a place on another piece, such as a button in a bubble.
    shape: Option<([Pixels; 4], f32)>,
    /// What a piece needs at its sides for moving there.
    room: Pixels,
    field: bool,
}

/// A reply that is out, for noticing that it did not arrive.
struct OutgoingReply {
    chat: String,
    text: String,
    /// How many like it had already failed.
    failed_before: usize,
}

pub struct Cards {
    home: Home,
    stack: Stack,
    calls: Vec<Ringing>,
    /// The call Velo is on has its card here.
    hosting: bool,
    watching: Option<gpui::Subscription>,
    /// Velo's own window is, which shows its account's calls itself.
    in_front: bool,
    clock: Instant,
    input: Entity<InputState>,
    replying: Option<String>,
    /// The compact card under the mouse, which shows its buttons.
    hovered: Option<String>,
    /// The last frame was in the middle of an animation.
    moving: bool,
    pile_open: bool,
    last_pile: Option<Pile>,
    spots: Rc<RefCell<Vec<Spot>>>,
    shadows: Entity<Shadows>,
    /// Where the mouse was when the stack came up. A mouse that has rested
    /// there since is not somebody reading.
    resting: Option<Point<Pixels>>,
    replies: Vec<OutgoingReply>,
    /// Chats seen with unread messages, whose card goes when they are read.
    unread: HashSet<String>,
    wake: Rc<tokio::sync::Notify>,
}

pub fn width(cx: &App) -> Pixels {
    metrics(cx).scaled(CARD + EDGE + SHADOW_ROOM)
}

/// The sizes of the chosen text size. Velo's own also follow how large its
/// window is, which means nothing to a card on the desktop.
fn metrics(cx: &App) -> Metrics {
    let settings = cx.product().settings();
    Metrics::new(settings.font_size, settings.density)
}

impl Cards {
    pub(super) fn new(
        home: Home,
        shadows: Entity<Shadows>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(crate::tr!(Reply)));
        cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.send(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        let wake = Rc::new(tokio::sync::Notify::new());
        let woken = wake.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(empty) = this.read_with(cx, |this, _| this.is_empty()) else {
                    return;
                };
                if empty {
                    // Nothing to show costs nothing.
                    woken.notified().await;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                if this
                    .update_in(cx, |this, window, cx| this.tick(window, cx))
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
        Self {
            home,
            stack: Stack::default(),
            calls: Vec::new(),
            hosting: false,
            watching: None,
            in_front: false,
            clock: Instant::now(),
            input,
            replying: None,
            hovered: None,
            moving: false,
            pile_open: false,
            last_pile: None,
            spots: Rc::default(),
            shadows,
            resting: None,
            replies: Vec::new(),
            unread: HashSet::new(),
            wake,
        }
    }

    fn is_empty(&self) -> bool {
        self.stack.is_empty() && self.calls.is_empty() && !self.hosting
    }

    fn now(&self) -> u64 {
        self.clock.elapsed().as_millis() as u64
    }

    /// Take a message in. Answers whether it may make a sound.
    pub fn receive(
        &mut self,
        message: Message,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.stack.fade = if moves(cx) { GO } else { 0 };
        self.greet(window, cx);
        let attention = self.attention(window, cx);
        let now = self.now();
        let sound = self.stack.push(message, now, &attention);
        self.wake.notify_one();
        desktop::set_visible(!self.is_empty());
        cx.notify();
        sound
    }

    /// Before the first card comes up.
    fn greet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_empty() {
            self.resting = desktop::mouse(window.scale_factor());
            // The language may be another one since.
            self.input.update(cx, |input, cx| {
                input.set_placeholder(crate::tr!(Reply), window, cx);
            });
        }
    }

    #[cfg(test)]
    pub(super) fn stay(&mut self) {
        self.stack.touched(u64::MAX / 2);
    }

    fn app<'a>(&self, cx: &'a App) -> Option<&'a WhatsAppApp> {
        Some(self.home.app.upgrade()?.read(cx))
    }

    /// Ask Velo to do something, outside of any update of this window.
    fn ask(
        &self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut WhatsAppApp, &mut Context<WhatsAppApp>) + 'static,
    ) {
        let app = self.home.app.clone();
        cx.defer(move |cx| {
            let _ = app.update(cx, act);
        });
    }

    /// What Velo knows by now: chats that were read, reactions, and replies
    /// that did not get out. Answers whether something changed.
    fn follow(&mut self, now: u64, cx: &App) -> bool {
        let Some(app) = self.home.app.upgrade() else {
            return false;
        };
        let app = app.read(cx);
        let mut changed = false;
        let cards: Vec<_> = self
            .stack
            .cards()
            .iter()
            .filter(|card| card.leaving.is_none() && !card.chat.is_empty())
            .map(|card| {
                let message = card.newest.words.message.clone();
                (card.chat.clone(), message, card.answer.is_some())
            })
            .collect();
        self.unread
            .retain(|chat| cards.iter().any(|(open, ..)| open == chat));
        for (chat, message, answered) in cards {
            if app.notified_chat_is_unread(&chat) {
                self.unread.insert(chat.clone());
            } else if !answered && self.unread.remove(&chat) {
                self.stack.read(&chat, now);
                changed = true;
                continue;
            }
            changed |= self
                .stack
                .show_reaction(&chat, app.notified_reaction(&chat, &message));
        }
        let stack = &mut self.stack;
        self.replies.retain(|reply| {
            let shown = stack.cards().iter().any(|card| {
                card.chat == reply.chat && matches!(card.answer, Some(Answer::Sent { .. }))
            });
            if shown && app.failed_replies(&reply.chat, &reply.text) > reply.failed_before {
                stack.answered(&reply.chat, reply.text.clone(), false, now);
                changed = true;
                return false;
            }
            shown
        });
        changed
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now();
        self.stack.close_all(now);
        self.stop_replying(window, cx);
        cx.notify();
    }

    fn words(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_owned()
    }

    fn attention(&mut self, window: &Window, cx: &App) -> Attention {
        let mut attention = Attention::default();
        if let Some(chat) = &self.replying
            && (desktop::has_keyboard() || !self.words(cx).is_empty())
        {
            attention.typing = Some(chat.clone());
        }
        let Some(mouse) = desktop::mouse(window.scale_factor()) else {
            return attention;
        };
        if self.resting == Some(mouse) {
            return attention;
        }
        self.resting = None;
        let spots = self.spots.borrow();
        let solid = || spots.iter().filter(|spot| spot.shape.is_some());
        let whole = solid()
            .map(|spot| spot.bounds)
            .reduce(|all, one| all.union(&one));
        attention.inside = whole.is_some_and(|whole| whole.contains(&mouse));
        // The innermost one: a button is laid out after the card it is on.
        attention.pointer = spots
            .iter()
            .rfind(|spot| spot.bounds.contains(&mouse))
            .map(|spot| (spot.chat.clone(), spot.controls));
        attention
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let attention = self.attention(window, cx);
        let now = self.now();
        // No animation is left half done, whatever became of its next frame.
        let mut changed = self.follow(now, cx)
            | self.stack.tick(now, &attention)
            | self.tick_calls(now, cx)
            | self.tick_live_call(cx)
            | self.moving;
        if let Some(pile) = self.stack.pile() {
            self.last_pile = Some(pile.clone());
        }
        // Open while the mouse is there, and the head stays until it leaves,
        // also when closing cards has left three or fewer.
        let open = attention.inside && (self.stack.pile().is_some() || self.pile_open);
        changed |= std::mem::replace(&mut self.pile_open, open) != open;
        if let Some(chat) = self.replying.clone() {
            let there = self
                .stack
                .cards()
                .iter()
                .any(|card| card.chat == chat && card.leaving.is_none())
                || self.rings_at(&chat);
            if !there || attention.typing.is_none() {
                self.stop_replying(window, cx);
                changed = true;
            }
        }
        if !attention.inside && self.hovered.take().is_some() {
            changed = true;
        }
        desktop::check_place();
        if changed {
            cx.notify();
        }
    }

    /// Let go of the call once the app has it back.
    fn tick_live_call(&mut self, cx: &App) -> bool {
        let here = self
            .app(cx)
            .is_some_and(|app| app.call_is_in_the_corner(cx));
        self.hosting && !here && std::mem::take(&mut self.hosting)
    }

    /// The window already has the keyboard here: the click itself took it.
    fn start_replying(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.replying.as_deref() != Some(chat) {
            self.input
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.replying = Some(chat.to_owned());
        }
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn stop_replying(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.replying.take().is_some() {
            self.input
                .update(cx, |input, cx| input.set_value("", window, cx));
            window.blur(cx);
        }
        desktop::give_back();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(chat), text) = (self.replying.clone(), self.words(cx)) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        if self.rings_at(&chat) {
            self.answer_in_words(&chat, text, cx);
            return;
        }
        self.stop_replying(window, cx);
        self.deliver(&chat, text, cx);
    }

    fn deliver(&mut self, chat: &str, text: String, cx: &mut Context<Self>) {
        let cards = cx.entity().downgrade();
        let chat = chat.to_owned();
        self.ask(cx, move |app, cx| {
            let failed_before = app.failed_replies(&chat, &text);
            let sent = app.reply_from_notification(&chat, &text, cx);
            cx.defer(move |cx| {
                let _ = cards.update(cx, |this, cx| {
                    let now = this.now();
                    this.stack.answered(&chat, text.clone(), sent, now);
                    if sent {
                        this.replies.push(OutgoingReply {
                            chat,
                            text,
                            failed_before,
                        });
                    }
                    cx.notify();
                });
            });
        });
    }

    fn react(&mut self, chat: &str, emoji: &'static str, cx: &mut Context<Self>) {
        let now = self.now();
        self.stack.touched(now);
        let card = self.stack.cards().iter().find(|card| card.chat == chat);
        if let Some(message) = card.map(|card| card.newest.words.message.clone()) {
            let chat = chat.to_owned();
            // What came of it is read back by `follow`.
            self.ask(cx, move |app, cx| {
                app.react_from_notification(chat, message, emoji, cx);
            });
        }
    }

    fn open(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close(chat, window, cx);
        if !chat.is_empty() {
            let (home, chat) = (self.home.clone(), chat.to_owned());
            cx.defer(move |cx| home.open(&chat, cx));
        }
    }

    fn close(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now();
        self.stack.close(chat, now);
        if self.replying.as_deref() == Some(chat) {
            self.stop_replying(window, cx);
        }
        cx.notify();
    }
}

fn moves(cx: &App) -> bool {
    !cx.reduce_motion()
        && crate::motion::level() != crate::motion::MotionLevel::Off
        && desktop::animations_wanted()
}

/// 0 to 1, fast at first.
fn eased(since: u64, now: u64, length: u64) -> f32 {
    let t = (now.saturating_sub(since) as f32 / length as f32).min(1.);
    1. - (1. - t).powi(3)
}

/// Everything a piece needs to be drawn, copied so that closures can keep it.
#[derive(Clone, Copy)]
struct Ink {
    m: Metrics,
    /// The card, and what lies on it: bubbles, the field, a title.
    ground: Hsla,
    raised: Hsla,
    edge: Hsla,
    text: Hsla,
    strong: Hsla,
    quiet: Hsla,
    accent: Hsla,
    on_accent: Hsla,
    danger: Hsla,
    mine: Hsla,
    hover: Hsla,
}

impl Ink {
    fn of(cx: &App) -> Self {
        let product = cx.product();
        let p = product.palette;
        let c = |colour| product.hsla(colour);
        let dark = product.preset.is_dark();
        Self {
            m: metrics(cx),
            ground: if dark {
                c(p.message_received.mix(p.scrim, 0.62))
            } else {
                c(p.message_received)
            },
            raised: if dark {
                c(p.message_received)
            } else {
                c(p.secondary)
            },
            edge: c(p.foreground).opacity(if dark { 0.12 } else { 0.10 }),
            text: c(p.foreground).opacity(0.9),
            strong: c(p.foreground),
            quiet: c(p.subtle_foreground),
            accent: c(p.primary),
            on_accent: cx.theme().primary_foreground,
            danger: c(p.danger),
            mine: c(p.message_sent),
            hover: c(p.foreground).opacity(0.10),
        }
    }

    fn u(&self, design: f32) -> Pixels {
        self.m.scaled(design)
    }
}

type Corners = [f32; 4];

impl Cards {
    /// Remember where something was laid out, and in which shape.
    fn mark(
        &self,
        place: &str,
        controls: bool,
        field: bool,
        shape: Option<([Pixels; 4], f32)>,
    ) -> AnyElement {
        self.lay(place, controls, field, shape, px(0.))
    }

    /// A piece that moves to its sides without changing its place.
    fn mark_with_room(
        &self,
        place: &str,
        corners: [Pixels; 4],
        alpha: f32,
        room: Pixels,
    ) -> AnyElement {
        self.lay(place, false, false, Some((corners, alpha)), room)
    }

    fn lay(
        &self,
        place: &str,
        controls: bool,
        field: bool,
        shape: Option<([Pixels; 4], f32)>,
        room: Pixels,
    ) -> AnyElement {
        let spots = self.spots.clone();
        let chat = place.to_owned();
        canvas(
            move |bounds, _, _| {
                spots.borrow_mut().push(Spot {
                    chat,
                    controls,
                    bounds,
                    shape,
                    room,
                    field,
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .into_any_element()
    }

    /// A box of its own on the desktop. The edge is drawn by the inner box, so
    /// the outer one is exactly the shape Windows and the shadow get.
    #[allow(clippy::too_many_arguments)]
    fn piece(
        &self,
        ink: &Ink,
        place: &str,
        controls: bool,
        field: bool,
        corners: Corners,
        ground: Hsla,
        edge: Option<Hsla>,
        alpha: f32,
    ) -> Div {
        let round = corners.map(|corner| ink.u(corner));
        div()
            .relative()
            .bg(ground)
            .rounded_tl(round[0])
            .rounded_tr(round[1])
            .rounded_br(round[2])
            .rounded_bl(round[3])
            .child(self.mark(place, controls, field, Some((round, alpha))))
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .rounded_tl(round[0])
                    .rounded_tr(round[1])
                    .rounded_br(round[2])
                    .rounded_bl(round[3])
                    .border(if edge.is_some() { px(1.5) } else { px(1.) })
                    .border_color(edge.unwrap_or(ink.edge)),
            )
    }

    /// A bubble, lying on the card.
    fn bubble(&self, ink: &Ink, card: &Card, corners: Corners) -> Div {
        div()
            .relative()
            .bg(ink.raised)
            .rounded_tl(ink.u(corners[0]))
            .rounded_tr(ink.u(corners[1]))
            .rounded_br(ink.u(corners[2]))
            .rounded_bl(ink.u(corners[3]))
            .child(self.mark(&card.chat, false, false, None))
    }

    /// The photo of the chat with the small Velo mark, on a card.
    fn chat_photo(&self, ink: &Ink, card: &Card, cx: &App) -> Div {
        let mark = ink.u(17.);
        div()
            .relative()
            .flex_none()
            .size(ink.u(42.))
            .child(self.chat_face(card, ink.u(42.), cx))
            .child(
                div()
                    .absolute()
                    .right(-ink.u(4.))
                    .bottom(-ink.u(4.))
                    .size(ink.u(21.))
                    .rounded(ink.u(7.5))
                    .bg(ink.ground)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(logo(mark, cx)),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn round_button(
        &self,
        ink: &Ink,
        card: &Card,
        name: &'static str,
        icon: impl Into<Icon>,
        size: f32,
        field: bool,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &str, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let chat = card.chat.clone();
        let (hover, icon) = (ink.hover, icon.into());
        div()
            .id(SharedString::from(format!("{name}:{chat}")))
            .relative()
            .flex_none()
            .size(ink.u(size))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(ink.quiet)
            .hover(move |style| style.bg(hover))
            .cursor_pointer()
            // The bubble underneath must neither light up nor open the chat.
            .occlude()
            .child(icon.with_size(ink.u(16.)))
            .child(self.mark(&card.chat, false, field, None))
            .on_click(cx.listener(move |this, _, window, cx| act(this, &chat, window, cx)))
            .into_any_element()
    }

    /// "now" and the close button.
    fn corner(&self, ink: &Ink, card: &Card, now: u64, cx: &mut Context<Self>) -> Div {
        let minutes = now.saturating_sub(card.newest.at) / 60_000;
        let age = match minutes {
            0 => crate::tr!(NotificationNow).to_owned(),
            n => crate::tr!(notification_minutes, n),
        };
        // Counted in place while the mouse keeps the card from growing.
        let older = if card.calm.is_none() { card.older() } else { 0 };
        let waiting = self.stack.held() + older;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(ink.u(3.))
            .text_size(ink.u(12.))
            .text_color(ink.quiet)
            .when(waiting > 0, |el| {
                el.child(
                    div()
                        .text_color(ink.accent)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("+{waiting}")),
                )
                .child("·")
            })
            .child(age)
            .child(self.round_button(
                ink,
                card,
                "close",
                IconName::Close,
                28.,
                false,
                cx,
                |this, chat, window, cx| this.close(chat, window, cx),
            ))
    }

    /// A message in one line, after the name of who wrote it in a group.
    fn line_of(&self, name: Option<Hsla>, bubble: &Bubble) -> StyledText {
        let words = &bubble.words;
        let mut text = String::new();
        let mut marks = Vec::new();
        if let Some(colour) = name {
            marks.push((0..words.sender.name.len(), bold(colour)));
            text.push_str(&words.sender.name);
            text.push(' ');
        }
        text.push_str(&words.line.replace('\n', " "));
        StyledText::new(text).with_highlights(marks)
    }

    /// The body of one message: words, and a photo that goes to the edges.
    fn body(&self, ink: &Ink, bubble: &Bubble, wide: f32) -> Div {
        let words = &bubble.words;
        let tags = words
            .tags
            .iter()
            .filter(|tag| words.text.get((*tag).clone()).is_some())
            .map(|tag| (tag.clone(), bold(ink.accent)));
        let text = (!words.text.is_empty())
            .then(|| StyledText::new(words.text.clone()).with_highlights(tags.collect::<Vec<_>>()));
        div()
            .children(text.map(|text| div().line_clamp(4).text_ellipsis().child(text)))
            .when_some(words.picture.as_ref(), |el, photo| {
                el.child(
                    div().mt(ink.u(8.)).mb(-ink.u(5.)).mx(-ink.u(10.)).child(
                        img(photo.0.source(false))
                            .w(ink.u(wide))
                            .h(ink.u(wide * PHOTO_SHAPE))
                            .rounded(ink.u(16.))
                            .object_fit(ObjectFit::Cover),
                    ),
                )
            })
    }

    /// Your reaction, over the corner of the bubble. The card keeps its size.
    fn badge(&self, ink: &Ink, card: &Card, emoji: &str) -> Div {
        div()
            .absolute()
            .bottom(-ink.u(13.))
            .right(-ink.u(12.))
            .h(ink.u(25.))
            .px(ink.u(7.))
            .rounded(ink.u(13.))
            .bg(ink.raised)
            .border_2()
            .border_color(ink.ground)
            .flex()
            .items_center()
            .child(emoji_symbol(emoji, ink.u(14.)))
            .child(self.mark(&card.chat, false, false, None))
    }

    /// A click on the words opens the chat.
    fn opens(
        &self,
        card: &Card,
        id: impl Into<SharedString>,
        el: Div,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let chat = card.chat.clone();
        el.id(id.into())
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open(&chat, window, cx);
            }))
    }

    /// What you answered.
    #[allow(clippy::too_many_arguments)]
    fn mine(
        &self,
        ink: &Ink,
        place: &str,
        text: &str,
        ticked: bool,
        at: u64,
        alpha: f32,
        now: u64,
        cx: &App,
    ) -> Div {
        let come = if moves(cx) { eased(at, now, COME) } else { 1. };
        div().flex().justify_end().opacity(come).child(
            self.piece(
                ink,
                place,
                false,
                false,
                [19., 7., 19., 19.],
                ink.mine,
                None,
                alpha * come,
            )
            .max_w_full()
            .px(ink.u(15.))
            .py(ink.u(10.))
            .flex()
            .items_end()
            .gap(ink.u(8.))
            .text_color(ink.strong)
            .child(div().min_w_0().line_clamp(3).child(text.to_owned()))
            .when(ticked, |el| {
                el.child(
                    Icon::new(IconName::Check)
                        .with_size(ink.u(17.))
                        .text_color(ink.accent),
                )
            }),
        )
    }

    /// The field to answer in.
    fn field(
        &self,
        ink: &Ink,
        place: &str,
        height: f32,
        alpha: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let writing = self.replying.as_deref() == Some(place);
        let for_field = place.to_owned();
        self.piece(
            ink,
            place,
            true,
            true,
            [height / 2.; 4],
            ink.ground,
            writing.then_some(ink.accent),
            alpha,
        )
        .h(ink.u(height))
        .flex()
        .items_center()
        .flex_1()
        .min_w_0()
        .px(ink.u(16.))
        .text_size(ink.u(14.))
        .cursor_text()
        .text_color(if writing { ink.strong } else { ink.quiet })
        .map(|el| {
            if writing {
                el.child(
                    crate::components::text_field(&self.input)
                        .appearance(false)
                        .bordered(false)
                        .w_full()
                        // The pill gives the space at the sides.
                        .px_0()
                        .text_size(ink.u(14.)),
                )
            } else {
                el.child(crate::tr!(Reply))
            }
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                if this.replying.as_deref() != Some(for_field.as_str()) || !desktop::has_keyboard()
                {
                    this.start_replying(&for_field, window, cx);
                    // The field that is about to appear must not take this
                    // very press as one outside of it.
                    window.prevent_default();
                }
            }),
        )
    }

    fn send_button(
        &self,
        ink: &Ink,
        place: &str,
        size: f32,
        alpha: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let hover = ink.accent.blend(ink.on_accent.opacity(0.14));
        self.piece(
            ink,
            place,
            true,
            false,
            [size / 2.; 4],
            ink.accent,
            Some(ink.accent),
            alpha,
        )
        .flex_none()
        .size(ink.u(size))
        .flex()
        .items_center()
        .justify_center()
        .text_color(ink.on_accent)
        .child(Icon::new(IconName::ArrowRight).with_size(ink.u(18.)))
        .id("send")
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
    }

    /// The row at the lower edge: the field and the emoji, or your answer.
    fn foot(&self, ink: &Ink, card: &Card, alpha: f32, now: u64, cx: &mut Context<Self>) -> Div {
        let ground = ink.ground;
        let part = |controls, field, corners, ground, edge, alpha| {
            self.piece(
                ink, &card.chat, controls, field, corners, ground, edge, alpha,
            )
        };
        let pill = |field, edge| {
            part(true, field, [21.; 4], ground, edge, alpha)
                .h(ink.u(42.))
                .flex()
                .items_center()
        };
        let mine = |text: &str, ticked: bool, at: u64| {
            self.mine(ink, &card.chat, text, ticked, at, alpha, now, cx)
        };
        let chat = card.chat.clone();
        match &card.answer {
            Some(Answer::Sent { text, at }) => return mine(text, true, *at),
            Some(Answer::Failed { text }) => {
                return div()
                    .flex()
                    .flex_col()
                    .gap(ink.u(8.))
                    .child(mine(text, false, 0))
                    .child(
                        div()
                            .flex()
                            .gap(ink.u(8.))
                            .child(
                                pill(false, None)
                                    .flex_1()
                                    .px(ink.u(16.))
                                    .text_size(ink.u(13.5))
                                    .text_color(ink.danger)
                                    .child(crate::tr!(NotSent)),
                            )
                            .child(
                                pill(false, None)
                                    .w(ink.u(42.))
                                    .justify_center()
                                    .text_color(ink.strong)
                                    .child(Icon::new(ProductIcon::RotateCw).with_size(ink.u(18.)))
                                    .id("retry")
                                    .cursor_pointer()
                                    .hover({
                                        let hover = ground.blend(ink.hover);
                                        move |style| style.bg(hover)
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let text =
                                            this.stack.cards().iter().find_map(|card| match &card
                                                .answer
                                            {
                                                Some(Answer::Failed { text })
                                                    if card.chat == chat =>
                                                {
                                                    Some(text.clone())
                                                }
                                                _ => None,
                                            });
                                        if let Some(text) = text {
                                            this.deliver(&chat, text, cx);
                                        }
                                    })),
                            ),
                    );
            }
            None => {}
        }
        let writing = self.replying.as_deref() == Some(card.chat.as_str());
        let has_words = writing && !self.words(cx).is_empty();
        let field = self.field(ink, &chat, 42., alpha, cx);
        let row = div().flex().gap(ink.u(8.)).child(field);
        if has_words {
            return row.child(self.send_button(ink, &chat, 42., alpha, cx));
        }
        if card.calm.is_some() && !card.bubbles.iter().any(|bubble| bubble.words.for_me) {
            return row.child(
                pill(false, None)
                    .w(ink.u(42.))
                    .justify_center()
                    .text_color(ink.strong)
                    .child(Icon::new(ProductIcon::BellOff).with_size(ink.u(18.)))
                    .id("mute")
                    .cursor_pointer()
                    .hover({
                        let hover = ground.blend(ink.hover);
                        move |style| style.bg(hover)
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close(&chat, window, cx);
                        let chat = chat.clone();
                        this.ask(cx, move |app, cx| app.mute_from_notification(chat, cx));
                    })),
            );
        }
        let lit = card.newest.reaction.clone();
        row.child(
            pill(false, None)
                .flex_none()
                .px(ink.u(10.))
                .gap(ink.u(3.))
                .children(
                    cx.product()
                        .quick_reactions
                        .iter()
                        .copied()
                        .take(EMOJI)
                        .enumerate()
                        .map(|(index, emoji)| {
                            let chat = chat.clone();
                            let hover = ink.hover;
                            let on = lit.as_deref() == Some(emoji);
                            div()
                                .id(("emoji", index))
                                .relative()
                                .size(ink.u(32.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(on, |el| el.bg(ink.accent.opacity(0.24)))
                                .when(!on, |el| el.hover(move |style| style.bg(hover)))
                                .cursor_pointer()
                                .child(emoji_symbol(emoji, ink.u(20.)))
                                .child(self.mark(&card.chat, true, false, None))
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.react(&chat, emoji, cx)),
                                )
                        }),
                ),
        )
    }

    fn coming(&self, card: &Card, bubble: &Bubble, now: u64, cx: &App) -> f32 {
        // The first ones come with the card.
        if bubble.at <= card.born || card.calm.is_some() || !moves(cx) {
            1.
        } else {
            eased(bubble.at, now, COME)
        }
    }

    /// The whole card of one chat, a person's or a group's: a title with a line
    /// under it, bubbles, and the reply row as pieces of its own below.
    fn chat_card(
        &self,
        ink: &Ink,
        card: &Card,
        alpha: f32,
        now: u64,
        cx: &mut Context<Self>,
    ) -> Div {
        let calm = card.calm.as_ref();

        let title = div()
            .flex()
            .items_center()
            .h(ink.u(28.))
            .gap(ink.u(9.))
            .child(self.chat_face(card, ink.u(28.), cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(ink.u(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink.strong)
                    .child(card.title.clone()),
            )
            .child(logo(ink.u(17.), cx))
            .child(self.corner(ink, card, now, cx));

        // Runs of one person, the busy chat's newest line among them.
        let mut rows = card.bubbles.clone();
        if let Some(calm) = calm
            && !rows.iter().any(|bubble| bubble.id == calm.newest.id)
        {
            rows.push(calm.newest.clone());
        }
        let written = rows.len();
        let mut runs: Vec<Vec<Bubble>> = Vec::new();
        for bubble in rows {
            match runs.last_mut() {
                Some(run) if run[0].words.sender.id == bubble.words.sender.id => run.push(bubble),
                _ => runs.push(vec![bubble]),
            }
        }

        // Words start under the name in a person's chat, and beside the
        // speaker's photo in a group.
        let indent = ink.u(if card.group { 49. } else { 39. });
        let mut people: Vec<AnyElement> = Vec::new();
        let more = calm.map_or(0, |calm| calm.count.saturating_sub(written));
        if let Some(calm) = calm
            && more > 0
        {
            people.push(
                div()
                    .flex()
                    .items_center()
                    .gap(ink.u(10.))
                    .ml(indent)
                    .text_size(ink.u(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink.strong)
                    .when(card.group, |el| {
                        el.child(self.faces(ink, &calm.faces, 26., ink.ground, cx))
                    })
                    .child(if more == 1 {
                        crate::tr!(OneMoreMessage).to_owned()
                    } else {
                        crate::tr!(more_messages, more)
                    })
                    .into_any_element(),
            );
        }
        for run in &runs {
            let who = &run[0].words.sender;
            let answers_you = run.iter().any(|bubble| bubble.words.reply);
            let mut name = card.group.then(|| {
                div()
                    .text_size(ink.u(13.5))
                    .line_height(ink.u(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.product().speaker(&who.id))
                    .flex()
                    .items_center()
                    .gap(ink.u(6.))
                    .child(div().min_w_0().truncate().child(who.name.clone()))
                    .when(answers_you, |el| {
                        el.child(
                            Icon::from(ProductIcon::Reply)
                                .with_size(ink.u(14.))
                                .text_color(ink.accent),
                        )
                    })
            });
            let mut column = div().flex_1().min_w_0().flex().flex_col().gap(ink.u(3.));
            // A person's bubbles follow each other; in a group one bubble
            // holds what somebody said, under the name.
            let parts: Vec<&[Bubble]> = if card.group {
                vec![run.as_slice()]
            } else {
                run.chunks(1).collect()
            };
            let last = parts.len() - 1;
            for (index, part) in parts.into_iter().enumerate() {
                let come = self.coming(card, &part[0], now, cx);
                let end = if index == last { 18. } else { 7. };
                let wide = if card.group { 292. } else { 302. };
                let lines = part.iter().enumerate().map(|(line, bubble)| {
                    let come = self.coming(card, bubble, now, cx);
                    self.body(ink, bubble, wide)
                        .when(line > 0, |el| el.mt(ink.u(3.)).opacity(come))
                });
                let el = self
                    .bubble(ink, card, [7., 18., 18., end])
                    .px(ink.u(14.))
                    .py(ink.u(8.))
                    .max_w_full()
                    .opacity(come)
                    .children(name.take())
                    .children(lines)
                    .when_some(
                        part.last().and_then(|b| b.reaction.as_deref()),
                        |el, emoji| el.child(self.badge(ink, card, emoji)),
                    );
                column = column.child(div().flex().child(el));
            }
            let row = div()
                .flex()
                .items_start()
                .gap(ink.u(9.))
                .map(|el| {
                    if card.group {
                        el.child(div().flex_none().child(self.face(who, ink.u(40.), cx)))
                    } else {
                        el.pl(indent)
                    }
                })
                .child(column);
            people.push(row.into_any_element());
        }
        let people = div().flex().flex_col().gap(ink.u(12.)).children(people);
        let foot = (!card.chat.is_empty()).then(|| self.foot(ink, card, alpha, now, cx));

        let words = self.opens(
            card,
            "open",
            div()
                .flex()
                .flex_col()
                .child(title.pl(ink.u(2.)))
                // Stops before the sides, like everything else on the card.
                .child(
                    div()
                        .h(px(1.))
                        .mt(ink.u(9.))
                        .mb(ink.u(if card.group { 12. } else { 9. }))
                        .bg(ink.edge),
                )
                .child(people),
            cx,
        );
        div()
            .flex()
            .flex_col()
            .gap(ink.u(8.))
            .child(
                self.piece(
                    ink, &card.chat, false, false, [26.; 4], ink.ground, None, alpha,
                )
                .pt(ink.u(12.))
                .px(ink.u(12.))
                .pb(ink.u(14.))
                .child(words),
            )
            .children(foot)
    }

    fn faces(&self, ink: &Ink, who: &[Person], size: f32, rim: Hsla, cx: &App) -> Div {
        let faces = who.iter().map(|who| self.face(who, ink.u(size), cx));
        overlapping(ink, faces.collect(), rim)
    }

    /// The picture of a person, or the silhouette Velo draws without one.
    fn face(&self, who: &Person, size: Pixels, cx: &App) -> Avatar {
        let key = self.app(cx).and_then(|app| app.person_picture(&who.id));
        Avatar::new(who.id.clone(), &who.name, size).picture(key, None)
    }

    fn chat_face(&self, card: &Card, size: Pixels, cx: &App) -> Avatar {
        let key = self
            .app(cx)
            .and_then(|app| app.notified_picture(&card.chat));
        Avatar::new(card.chat.clone(), &card.title, size)
            .unmarked_group(card.group)
            .picture(key, None)
    }

    /// One of several chats: a single line, and buttons under the mouse that
    /// take the place of the number, so nothing moves.
    fn small_card(&self, ink: &Ink, card: &Card, alpha: f32, cx: &mut Context<Self>) -> Div {
        let newest = card.calm.as_ref().map_or(&card.newest, |calm| &calm.newest);
        let count = card.calm.as_ref().map_or(card.total, |calm| calm.count);
        let name = card
            .group
            .then(|| cx.product().speaker(&newest.words.sender.id));
        let hovered = self.hovered.as_deref() == Some(card.chat.as_str());
        let chat = card.chat.clone();
        let bubble = self
            .piece(
                ink, &card.chat, false, false, [24.; 4], ink.ground, None, alpha,
            )
            .w_full()
            .pl(ink.u(12.))
            .pr(ink.u(15.))
            .py(ink.u(11.))
            .flex()
            .items_center()
            .gap(ink.u(12.))
            .child(self.chat_photo(ink, card, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(ink.u(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ink.strong)
                            .child(card.title.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(ink.u(6.))
                            .when(card.group, |el| {
                                el.child(div().flex_none().child(self.face(
                                    &newest.words.sender,
                                    ink.u(18.),
                                    cx,
                                )))
                            })
                            .child(div().min_w_0().truncate().child(self.line_of(name, newest))),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(ink.u(66.))
                    .h(ink.u(32.))
                    .mr(-ink.u(8.))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(ink.u(2.))
                    .map(|el| {
                        if hovered {
                            el.child(self.round_button(
                                ink,
                                card,
                                "small-reply",
                                ProductIcon::Reply,
                                32.,
                                true,
                                cx,
                                |this, chat, window, cx| this.start_replying(chat, window, cx),
                            ))
                            .child(self.round_button(
                                ink,
                                card,
                                "close",
                                IconName::Close,
                                32.,
                                false,
                                cx,
                                |this, chat, window, cx| this.close(chat, window, cx),
                            ))
                        } else if count > 1 {
                            el.child(
                                div()
                                    .mr(ink.u(8.))
                                    .min_w(ink.u(24.))
                                    .h(ink.u(24.))
                                    .px(ink.u(7.))
                                    .rounded(ink.u(12.))
                                    .bg(ink.accent)
                                    .text_color(ink.on_accent)
                                    .text_size(ink.u(13.))
                                    .font_weight(FontWeight::BOLD)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(count.to_string()),
                            )
                        } else {
                            el
                        }
                    }),
            );
        let bubble = self.opens(card, "open", bubble, cx).on_hover(cx.listener(
            move |this, over: &bool, _, cx| {
                if *over {
                    this.hovered = Some(chat.clone());
                } else if this.hovered.as_deref() == Some(chat.as_str()) {
                    this.hovered = None;
                }
                cx.notify();
            },
        ));
        div().child(bubble)
    }

    /// "9 messages from 5 chats", with two edges peeking out underneath.
    fn pile_head(&self, ink: &Ink, pile: &Pile, alpha: f32, cx: &mut Context<Self>) -> Div {
        let Some(any) = self.stack.cards().last() else {
            return div();
        };
        let size = ink.u(42.);
        let strip = |left: f32, right: f32, bottom: f32, ground: Hsla| {
            self.piece(ink, &any.chat, true, false, [24.; 4], ground, None, alpha)
                .absolute()
                .left(ink.u(left))
                .right(ink.u(right))
                .bottom(ink.u(bottom))
                .h(ink.u(44.))
        };
        let faces = self
            .stack
            .cards()
            .iter()
            .rev()
            .take(6)
            .map(|card| self.chat_face(card, ink.u(28.), cx))
            .collect();
        div()
            .relative()
            .pb(ink.u(16.))
            .when(!self.pile_open, |el| {
                el.child(strip(28., 28., 0., ink.raised))
                    .child(strip(14., 14., 8., ink.ground))
            })
            .child(
                self.piece(
                    ink, &any.chat, true, false, [24.; 4], ink.ground, None, alpha,
                )
                .w_full()
                .pl(ink.u(12.))
                .pr(ink.u(15.))
                .py(ink.u(11.))
                .flex()
                .items_start()
                .gap(ink.u(12.))
                .child(logo(size, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .h(ink.u(21.))
                                .mr(-ink.u(8.))
                                .child(
                                    div()
                                        .text_size(ink.u(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(ink.strong)
                                        .child(crate::tr!(
                                            messages_from_chats,
                                            pile.messages,
                                            pile.chats
                                        )),
                                )
                                .child(self.round_button(
                                    ink,
                                    any,
                                    "close-all",
                                    IconName::Close,
                                    28.,
                                    false,
                                    cx,
                                    |this, _, window, cx| {
                                        this.clear(window, cx);
                                    },
                                )),
                        )
                        .child(
                            div()
                                .mt(ink.u(7.))
                                .child(overlapping(ink, faces, ink.ground)),
                        ),
                ),
            )
    }
}

fn overlapping(ink: &Ink, faces: Vec<Avatar>, rim: Hsla) -> Div {
    div()
        .flex()
        .children(faces.into_iter().enumerate().map(|(i, face)| {
            div()
                .flex_none()
                .rounded_full()
                .p(ink.u(2.5))
                .m(-ink.u(2.5))
                .bg(rim)
                .when(i > 0, |el| el.ml(-ink.u(11. + 2.5)))
                .child(face)
        }))
}

/// Velo's own mark in the chosen accent, as in the title row.
fn logo(size: Pixels, cx: &App) -> Div {
    div()
        .flex_none()
        .size(size)
        .rounded(size * 0.28)
        .bg(cx.theme().primary)
        .flex()
        .items_center()
        .justify_center()
        .child(
            Icon::from(ProductIcon::VeloMark)
                .size(size * 0.68)
                // White on every accent, as on the app's own icon.
                .text_color(gpui::white()),
        )
}

fn bold(colour: Hsla) -> HighlightStyle {
    HighlightStyle {
        color: Some(colour),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    }
}

impl Render for Cards {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.spots.borrow_mut().clear();
        let ink = Ink::of(cx);
        let now = self.now();
        let animate = moves(cx);
        let cards = self.stack.cards().to_vec();

        // Still moving: ask for the next frame.
        let running = |since: u64, length: u64| now.saturating_sub(since) < length;
        self.moving = animate
            && cards.iter().any(|card| {
                running(card.born, COME)
                    || card.leaving.is_some_and(|at| running(at, GO))
                    || card.bubbles.iter().any(|bubble| running(bubble.at, COME))
                    || matches!(&card.answer, Some(Answer::Sent { at, .. }) if running(*at, COME))
            });
        self.moving |= animate && self.calls_moving(now);
        if self.moving {
            window.request_animation_frame();
        }

        let phase = |card: &Card| -> (f32, f32) {
            if !animate {
                return (1., 0.);
            }
            let here = eased(card.born, now, COME);
            let gone = card.leaving.map_or(0., |at| eased(at, now, GO));
            (here * (1. - gone), TRAVEL * (1. - here) + TRAVEL * gone)
        };

        let pile = if self.pile_open {
            self.stack.pile().or(self.last_pile.as_ref()).cloned()
        } else {
            self.stack.pile().cloned()
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        if pile.is_none() || self.pile_open {
            let alone = cards.len() == 1 && pile.is_none();
            // Newest on top. A pile opens to its newest six.
            for card in cards.iter().rev().take(6) {
                let (alpha, down) = phase(card);
                let whole = alone
                    || card.answer.is_some()
                    || self.replying.as_deref() == Some(card.chat.as_str());
                let el = if !whole {
                    self.small_card(&ink, card, alpha, cx)
                } else {
                    self.chat_card(&ink, card, alpha, now, cx)
                };
                rows.push(
                    div()
                        .relative()
                        .top(ink.u(down))
                        .opacity(alpha)
                        .child(el)
                        .into_any_element(),
                );
            }
        }
        if let Some(pile) = &pile {
            let (alpha, down) = cards.last().map_or((1., 0.), |card| {
                // The pile itself does not come again with every chat.
                let (alpha, down) = phase(card);
                if card.leaving.is_some() {
                    (alpha, down)
                } else {
                    (1., 0.)
                }
            });
            rows.push(
                div()
                    .relative()
                    .top(ink.u(down))
                    .opacity(alpha)
                    .child(self.pile_head(&ink, pile, alpha, cx))
                    .into_any_element(),
            );
        }

        for call in self.call_cards(&ink, now, cx) {
            rows.push(call.into_any_element());
        }
        // Nearest to the corner, where it stays while the others come and go.
        if let Some(call) = self.live_call(&ink, cx) {
            rows.push(div().flex().justify_end().child(call).into_any_element());
        }

        let spots = self.spots.clone();
        let shadows = self.shadows.clone();
        // Last in the tree, so every piece has said where it is.
        let report = canvas(
            move |_, _, cx| {
                let spots = spots.borrow();
                let pieces: Vec<Piece> = spots
                    .iter()
                    .filter_map(|spot| {
                        let (corners, alpha) = spot.shape?;
                        Some(Piece {
                            bounds: spot.bounds,
                            corners,
                            alpha,
                            room: spot.room,
                        })
                    })
                    .collect();
                let fields = spots
                    .iter()
                    .filter(|spot| spot.field)
                    .map(|spot| spot.bounds)
                    .collect();
                // Hidden only now that nothing is drawn, so that the next
                // card does not come up with a glimpse of this one.
                if pieces.is_empty() {
                    desktop::set_visible(false);
                }
                if desktop::set_pieces(pieces.clone(), fields) {
                    cx.defer(move |cx| {
                        shadows.update(cx, |shadows, cx| {
                            shadows.pieces = pieces;
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size(px(1.));

        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .justify_end()
            .items_end()
            .pr(ink.u(EDGE))
            .pb(ink.u(EDGE))
            .font_family(cx.theme().font_family.clone())
            .text_size(ink.u(14.5))
            .line_height(ink.u(21.))
            .text_color(ink.text)
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if let Some(chat) = this.replying.clone() {
                    if this.rings_at(&chat) {
                        this.stop_replying(window, cx);
                        cx.notify();
                        return;
                    }
                    this.close(&chat, window, cx);
                }
            }))
            .child(
                div()
                    .w(ink.u(CARD))
                    .flex()
                    .flex_col()
                    .gap(ink.u(10.))
                    .children(rows),
            )
            .child(report)
    }
}

/// The soft shadows, in the window underneath.
#[derive(Default)]
pub struct Shadows {
    pieces: Vec<Piece>,
}

impl Render for Shadows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let product = cx.product();
        let dark = product.preset.is_dark();
        let colour = product.hsla(product.palette.scrim);
        let m = metrics(cx);
        gpui::left_to_right(div().size_full().children(self.pieces.iter().map(|piece| {
            div()
                .absolute()
                .left(piece.bounds.left())
                .top(piece.bounds.top())
                .w(piece.bounds.size.width)
                .h(piece.bounds.size.height)
                .rounded_tl(piece.corners[0])
                .rounded_tr(piece.corners[1])
                .rounded_br(piece.corners[2])
                .rounded_bl(piece.corners[3])
                .shadow(vec![BoxShadow {
                    color: colour.opacity(if dark { 0.36 } else { 0.20 } * piece.alpha),
                    offset: point(px(0.), m.scaled(6.)),
                    blur_radius: m.scaled(20.),
                    spread_radius: px(0.),
                    inset: false,
                }])
        })))
    }
}
