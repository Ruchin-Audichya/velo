//! The call card: a small card for every stage of a call.
//!
//! Who it is with and how long is one piece, the buttons are another under
//! it. A call with pictures is the picture itself. Whatever is wrong is said
//! in the line where the time stands, so nothing on the card changes places
//! when a connection does.
//!
//! The same card is drawn in two places: over Velo's window, where it can be
//! dragged and made large, and in the corner of the screen while another
//! program is in front. [`Setting`] is what differs between the two.

mod devices;
mod dock;
mod line;
mod picture;
mod ringing;
mod voice;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Div, DragMoveEvent, Entity, Hsla, InteractiveElement,
    IntoElement, ParentElement, Pixels, StatefulInteractiveElement, Styled, Window, div, px,
    relative,
};
use gpui_component::ActiveTheme as _;

use crate::app::{AcceptCall, CALL_CONTEXT, DeclineCall, ToggleMute, WhatsAppApp};
use crate::theme::{ActiveProductTheme as _, Metrics};
use velo_core::Stage;

/// How wide the card is, and how much a long name may add.
const WIDTH: f32 = 212.;
const WIDEST: f32 = 300.;
/// Between the card and what hangs on it.
const GAP: f32 = 7.;
/// Tells whoever has to know where a piece lies, with its four corners.
type Mark<'a> = &'a dyn Fn([Pixels; 4]) -> Option<AnyElement>;

/// Where the card is drawn.
#[derive(Clone, Copy)]
pub(crate) struct Setting<'a> {
    pub metrics: Metrics,
    /// In the corner of the screen, in a window that is only its pieces.
    pub desktop: bool,
    /// A list or a hint opens above the card, because it lies low.
    pub above: bool,
    pub mark: Mark<'a>,
}

impl Setting<'_> {
    fn u(&self, design: f32) -> Pixels {
        self.metrics.scaled(design)
    }

    /// A box of its own on whatever is behind the card.
    fn piece(&self, radius: Pixels, ink: &Ink) -> Div {
        div()
            .relative()
            .bg(ink.ground)
            .rounded(radius)
            .border_1()
            .border_color(ink.edge)
            // On the desktop another window draws them.
            .when(!self.desktop, |el| el.shadow_lg())
            .children((self.mark)([radius; 4]))
    }
}

/// The colours of the card, opaque in every look.
#[derive(Clone, Copy)]
struct Ink {
    ground: Hsla,
    /// A button on the ground.
    raised: Hsla,
    edge: Hsla,
    strong: Hsla,
    quiet: Hsla,
    good: Hsla,
    warn: Hsla,
    bad: Hsla,
}

impl Ink {
    fn of(cx: &App) -> Self {
        let product = cx.product();
        let p = product.palette;
        let c = |colour| product.hsla(colour);
        let dark = product.preset.is_dark();
        let ground = if dark {
            c(p.message_received.mix(p.scrim, 0.62))
        } else {
            c(p.message_received)
        };
        let strong = c(p.foreground);
        Self {
            ground,
            raised: ground.blend(strong.opacity(0.09)),
            edge: ground.blend(strong.opacity(if dark { 0.13 } else { 0.10 })),
            strong,
            quiet: c(p.subtle_foreground),
            good: cx.theme().success,
            warn: cx.theme().warning,
            bad: cx.theme().danger,
        }
    }
}

/// Carried by the drag so GPUI routes move events to the card.
#[derive(Clone)]
struct CallCardDrag;

/// The card moves itself, so the drag needs no ghost following the pointer.
struct DragPreview;

impl gpui::Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// The card over Velo's window, `top` under its title row.
///
/// Nothing when no call is up, or while the corner of the screen has it.
pub fn render_call_card(
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    top: Pixels,
    cx: &App,
) -> Option<AnyElement> {
    if app.call_is_in_the_corner(cx) {
        return None;
    }
    let card = app.call_card(cx);
    let large = card.is_maximized();
    let inset = metrics.space_xl();
    // Made large it takes all of the window but the row with its buttons.
    // A page has no such row of ours.
    let title = if cfg!(target_family = "wasm") {
        Pixels::ZERO
    } else {
        gpui_component::TITLE_BAR_HEIGHT
    };
    let top = if large { title } else { title + top };
    let offset = if large {
        gpui::Point::default()
    } else {
        // Clamped for drawing without disturbing what was stored: a window
        // that shrinks and grows again puts the card back where it was put.
        card.drawn_offset(top, inset)
    };
    let setting = Setting {
        metrics,
        desktop: false,
        above: card.lies_low(top),
        mark: &|_| None,
    };
    let body = render_call(app, &entity, setting, cx)?;
    let (measured, room) = card.measurements();
    let focus = app.call_focus();
    Some(
        div()
            .absolute()
            .inset_0()
            .when(large, |el| {
                let ground = div().absolute().inset_0().top(title);
                el.child(ground.occlude().bg(cx.theme().background))
            })
            .child(
                gpui::canvas(move |bounds, _, _| room.set(bounds.size), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .id("call-card")
                    .debug_selector(|| "call-card".into())
                    // What lies under the card is not what the mouse is on.
                    .occlude()
                    .key_context(CALL_CONTEXT)
                    .track_focus(focus)
                    .absolute()
                    .top(top + offset.y)
                    .right(inset - offset.x)
                    .when(large, |el| el.left(inset).bottom(inset).flex())
                    .map(|el| keys(el, &entity))
                    .map(|el| {
                        if large {
                            el
                        } else {
                            draggable(el, card.is_dragging(), top, inset, &entity)
                        }
                    })
                    .child(
                        gpui::canvas(
                            move |bounds, _, _| measured.set(bounds.size),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(body),
            )
            .into_any_element(),
    )
}

/// Enter answers and Escape ends, while the card has the keyboard.
fn keys(el: gpui::Stateful<Div>, entity: &Entity<WhatsAppApp>) -> gpui::Stateful<Div> {
    let (accept, mute, decline) = (entity.clone(), entity.clone(), entity.clone());
    el.on_action(move |_: &AcceptCall, window, cx| {
        accept.update(cx, |app, cx| {
            // Enter in the answer sends it, and is not a yes to the call.
            if !app.writing_to_caller(window, cx) {
                app.accept_call(cx);
            }
        });
    })
    .on_action(move |_: &ToggleMute, _, cx| {
        mute.update(cx, |app, cx| app.toggle_call_muted(cx));
    })
    // Escape closes what is open before it ends anything.
    .on_action(move |_: &DeclineCall, window, cx| {
        decline.update(cx, |app, cx| {
            if app.writing_to_caller(window, cx) {
                app.stop_writing_to_caller(window, cx);
            } else if app.call_card(cx).device_menu {
                app.show_call_devices(false, cx);
            } else {
                app.hang_up(cx);
            }
        });
    })
}

/// Moved by any part of it that is not a button.
fn draggable(
    el: gpui::Stateful<Div>,
    dragging: bool,
    top: Pixels,
    inset: Pixels,
    entity: &Entity<WhatsAppApp>,
) -> gpui::Stateful<Div> {
    let (down, moved, up) = (entity.clone(), entity.clone(), entity.clone());
    el.when(dragging, |el| el.cursor(gpui::CursorStyle::ClosedHand))
        .on_mouse_down(gpui::MouseButton::Left, move |event, _, cx| {
            down.update(cx, |app, cx| app.begin_call_drag(event.position, cx));
        })
        .on_drag(CallCardDrag, |_, _, _, cx| cx.new(|_| DragPreview))
        .on_drag_move(move |event: &DragMoveEvent<CallCardDrag>, _, cx| {
            moved.update(cx, |app, cx| {
                app.drag_call_card(event.event.position, top, inset, cx)
            });
        })
        .on_mouse_up(gpui::MouseButton::Left, move |_, _, cx| {
            up.update(cx, |app, cx| app.end_call_drag(cx));
        })
}

/// The card and all that hangs on it, for either place.
pub(crate) fn render_call(
    app: &WhatsAppApp,
    entity: &Entity<WhatsAppApp>,
    setting: Setting,
    cx: &App,
) -> Option<AnyElement> {
    let ink = Ink::of(cx);
    let state = app.call_state(cx);
    let card = app.call_card(cx);
    let large = card.is_maximized() && !setting.desktop;
    let Some(stage) = state.stage() else {
        let over = app.call_over(cx)?;
        return Some(ringing::over(over, app, entity, setting, &ink, cx));
    };
    let (body, foot, said) = match stage {
        Stage::Incoming(call) => {
            // Among the cards in the corner this one rings by itself.
            if setting.desktop || app.call_put_away(&call.call_id, cx) {
                return None;
            }
            (
                ringing::incoming(call, app, entity, setting, &ink, cx),
                ringing::answers(call, app, entity, setting, &ink, cx),
                None,
            )
        }
        Stage::Outgoing(call) => (
            ringing::outgoing(call, app, setting, &ink),
            dock::dock(None, app, entity, setting, &ink, cx).into_any_element(),
            None,
        ),
        Stage::Active(call) => {
            let said = line::of(call, app, cx);
            let body = if call.shows_video() {
                picture::active(call, &said, app, entity, setting, &ink, large, cx)
            } else {
                voice::active(call, &said, app, entity, setting, &ink, cx)
            };
            let dock = dock::dock(Some(call), app, entity, setting, &ink, cx).into_any_element();
            (body, dock, said.hint)
        }
    };
    // One thing at a time: the list somebody opened, or why it sounds bad.
    let extra = if card.device_menu {
        Some(devices::menu(app, entity, setting, &ink, cx))
    } else {
        said.filter(|_| card.hint)
            .map(|hint| line::hint(hint, setting, &ink))
    };
    let waiting = state
        .waiting()
        .filter(|_| !setting.desktop)
        .map(|waiting| ringing::waiting(waiting, app, entity, setting, &ink, cx));
    Some(
        div()
            .relative()
            .flex()
            .flex_col()
            .items_end()
            .gap(setting.u(GAP))
            .when(large, |el| el.size_full().items_center())
            .child(
                // The buttons stand under the middle of the card.
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(setting.u(GAP))
                    .when(large, |el| el.flex_1().w_full().min_h_0())
                    .child(body)
                    .child(foot),
            )
            .children(waiting)
            // Out of the flow, so that opening it moves nothing.
            .children(extra.map(|extra| {
                div()
                    .absolute()
                    .right_0()
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .map(|el| {
                        if large {
                            el.left_0()
                                .bottom(setting.u(dock::HEIGHT + 2. * GAP))
                                .flex()
                                .justify_center()
                        } else if setting.above {
                            el.bottom(relative(1.)).mb(setting.u(GAP))
                        } else {
                            el.top(relative(1.)).mt(setting.u(GAP))
                        }
                    })
                    .child(extra)
            }))
            .into_any_element(),
    )
}

/// The picture of a person, or their letter. Round.
fn face(jid: &str, name: &str, size: Pixels, app: &WhatsAppApp) -> super::Avatar {
    super::Avatar::new(jid.to_owned(), name, size).picture(app.person_picture(jid), None)
}

/// The person filling a card: their picture, or their colour and letter.
fn poster(
    jid: &str,
    name: &str,
    letter: Pixels,
    round: Pixels,
    app: &WhatsAppApp,
    cx: &App,
) -> Div {
    let fill = div().absolute().inset_0().rounded(round);
    let picture = app
        .person_picture(jid)
        .and_then(|key| crate::session::get_avatar_image(&key));
    match picture {
        Some(picture) => fill.child(
            gpui::img(picture)
                .absolute()
                .inset_0()
                .size_full()
                .rounded(round)
                .map(|el| gpui::StyledImage::object_fit(el, gpui::ObjectFit::Cover)),
        ),
        None => fill
            .bg(gpui::black().blend(cx.product().speaker(jid).opacity(0.72)))
            .flex()
            .items_center()
            .justify_center()
            .text_size(letter)
            .line_height(letter * 1.1)
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(gpui::white().opacity(0.92))
            .child(crate::utils::first_letter(name)),
    }
}

/// A hairline over a picture's edge, which its own colours may not show.
fn rim(round: Pixels) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(round)
        .border(px(1.))
        .border_color(gpui::white().opacity(0.14))
}
