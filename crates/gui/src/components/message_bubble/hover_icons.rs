//! What stands beside the message under the pointer: react and reply, as two
//! small icons. Everything else is in the menu on a right-click.
//!
//! Where they stand depends on how wide the bubble came out, which nobody
//! knows before the row is laid out. So the row only keeps a gutter free, and
//! they are placed once the bubble has its bounds. Nothing in the timeline
//! moves for them, nor for the quick reactions that open above them.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Anchor, AnyElement, App, AvailableSpace, Bounds, Edges, Element, ElementId, Entity,
    GlobalElementId, InspectorElementId, InteractiveElement as _, IntoElement, LayoutId,
    MouseButton, ParentElement as _, Pixels, Point, Position, SharedString, Size,
    StatefulInteractiveElement as _, Style, Styled as _, Window, anchored, deferred, div, point,
    prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Icon;
use gpui_component::button::{Button, ButtonVariants as _};

use velo_core::{ChatMessage, PostingBlock};

use super::reactions::render_reaction_picker;
use crate::app::{BubbleIds, WhatsAppApp};
use crate::components::ProductIcon;
use crate::theme::liquid_glass::{self, Surface};
use crate::theme::{ActiveProductTheme as _, Metrics};

/// One of the icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    React,
    Reply,
}

/// What this account may do with a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Answers {
    pub react: bool,
    pub reply: bool,
}

/// A message on the server and still there can be reacted to, by members of a
/// group where only admins write as well. A reply is a message, and needs
/// leave to write.
pub(crate) fn answers(
    message: &ChatMessage,
    chat_jid: &str,
    block: Option<PostingBlock>,
) -> Answers {
    let react = !chat_jid.ends_with("@newsletter")
        && matches!(block, None | Some(PostingBlock::AdminsOnly))
        && !message.revoked
        && message.system.is_none()
        && (!message.is_from_me || message.status.has_left_this_device());
    Answers {
        react,
        reply: react && block.is_none(),
    }
}

/// The icons a message has, if there is `room` for them.
fn fitting(answers: Answers, room: Pixels, metrics: Metrics) -> Vec<Part> {
    let parts: Vec<_> = [
        answers.react.then_some(Part::React),
        answers.reply.then_some(Part::Reply),
    ]
    .into_iter()
    .flatten()
    .collect();
    // The gutter is exactly as wide as both, and layout rounds.
    if width(parts.len(), metrics) <= room + metrics.hairline() {
        parts
    } else {
        Vec::new()
    }
}

fn width(parts: usize, metrics: Metrics) -> Pixels {
    metrics.hover_target() * parts as f32
        + metrics.space_xxs() * parts.saturating_sub(1) as f32
        + metrics.space_xxs() * 2.0
}

/// What every row keeps free beside its bubble, whatever the message allows:
/// a bubble must not change its width when the message is sent or deleted.
pub(crate) fn gutter_width(metrics: Metrics) -> Pixels {
    width(2, metrics)
}

/// How much of the row is free on the icons' side of the bubble.
fn room(bubble: Bounds<Pixels>, row: Bounds<Pixels>, on_the_right: bool, gap: Pixels) -> Pixels {
    if on_the_right {
        bubble.left() - gap - row.left()
    } else {
        row.right() - gap - bubble.right()
    }
}

/// Where the icons go: centred on a short bubble, and at the foot of a tall
/// one, or of what can be seen of it.
fn origin(
    bubble: Bounds<Pixels>,
    seen: Bounds<Pixels>,
    icons: Size<Pixels>,
    on_the_right: bool,
    gap: Pixels,
) -> Point<Pixels> {
    let x = if on_the_right {
        bubble.left() - gap - icons.width
    } else {
        bubble.right() + gap
    };
    let y = if bubble.size.height <= icons.height * 3.0 {
        bubble.top() + (bubble.size.height - icons.height) / 2.0
    } else {
        (bubble.bottom().min(seen.bottom() - gap) - icons.height).max(bubble.top())
    };
    point(x, y)
}

/// A bubble that writes down where it was laid out.
///
/// Not a listener on the row: with one of those the list drops the rows it has
/// drawn, and draws them all again while it scrolls.
pub(super) struct Measured {
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    bubble: AnyElement,
}

impl Measured {
    pub fn new(bounds: Rc<Cell<Option<Bounds<Pixels>>>>, bubble: impl IntoElement) -> Self {
        Self {
            bounds,
            bubble: bubble.into_any_element(),
        }
    }
}

impl Element for Measured {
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
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.bubble.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.bounds.set(Some(bounds));
        self.bubble.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.bubble.paint(window, cx);
    }
}

/// Whether the pointer is over `row`, or a screen reader reads what is there
/// without one.
fn is_wanted(row: Bounds<Pixels>, window: &Window) -> bool {
    row.contains(&window.mouse_position()) || window.is_a11y_active()
}

/// What stands in for the icons in the other rows: it only asks whether the
/// pointer is over the row of the hover group `group`, which has the row drawn
/// again when it comes.
fn waiting(group: SharedString, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut waiting = div()
        .invisible()
        .group_hover(group, |style| style.visible())
        .into_any_element();
    waiting.layout_as_root(Size::default(), window, cx);
    waiting
}

/// The icons of one row. They fill the row without taking room in it, and are
/// drawn beside the bubble whose bounds the row has just written down.
pub(super) struct HoverIcons {
    pub ids: BubbleIds,
    pub bubble: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the conversation is seen. The clip around the row does not say:
    /// the list draws its rows further than that, to scroll them.
    pub in_sight: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub from_me: bool,
    pub answers: Answers,
    /// Shown without the pointer, while its picker is open.
    pub held: bool,
    /// Whether the picker is open, and whether that is the full one, which
    /// stands under the bubble.
    pub picker_open: bool,
    pub picker_full: bool,
    pub entity: Entity<WhatsAppApp>,
    pub metrics: Metrics,
}

impl HoverIcons {
    fn button(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        face: AnyElement,
    ) -> Button {
        let label = label.into();
        Button::new(id)
            .ghost()
            .rounded_full()
            .size(self.metrics.hover_target())
            .p_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .accessibility_label(label.clone())
            .tooltip(label)
            .child(face)
    }

    fn icon(&self, icon: ProductIcon, cx: &App) -> AnyElement {
        Icon::from(icon)
            .size(self.metrics.icon())
            .text_color(cx.theme().foreground.opacity(0.8))
            .into_any_element()
    }

    /// Opens the quick reactions, and closes them again.
    fn react(&self, cx: &App) -> AnyElement {
        let entity = self.entity.clone();
        let id = Arc::clone(&self.ids.selection_key);
        self.button(
            self.ids.react.clone(),
            crate::tr!(React),
            self.icon(ProductIcon::Smile, cx),
        )
        .when(self.picker_open, |el| {
            el.bg(cx.theme().foreground.opacity(0.1))
        })
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            entity.update(cx, |app, cx| app.toggle_reaction_picker(&id, cx));
        })
        .into_any_element()
    }

    fn reply(&self, cx: &App) -> AnyElement {
        let entity = self.entity.clone();
        let id = Arc::clone(&self.ids.selection_key);
        self.button(
            self.ids.reply.clone(),
            crate::tr!(Reply),
            self.icon(ProductIcon::Reply, cx),
        )
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            entity.update(cx, |app, cx| app.begin_reply(&id, window, cx));
        })
        .into_any_element()
    }

    /// The quick reactions over the icons at `beside`, or under them where
    /// `seen` ends too soon. They float, so no message makes room for them.
    /// Our own bubbles are on the right, or on the left in a window laid out
    /// from right to left.
    fn on_the_right(&self) -> bool {
        self.from_me != gpui::right_to_left()
    }

    fn strip(
        &self,
        beside: Bounds<Pixels>,
        seen: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let gap = self.metrics.space_xs();
        let id = Arc::clone(&self.ids.selection_key);
        let above = beside.top() - gap - self.metrics.touch_target() >= seen.top();
        let y = if above {
            beside.top() - gap
        } else {
            beside.bottom() + gap
        };
        let (anchor, x) = match (self.on_the_right(), above) {
            (false, true) => (Anchor::BottomLeft, beside.left()),
            (false, false) => (Anchor::TopLeft, beside.left()),
            (true, true) => (Anchor::BottomRight, beside.right()),
            (true, false) => (Anchor::TopRight, beside.right()),
        };
        // The first of the icons. A press on it is its own to answer: closed
        // here already, its click would open the reactions again.
        let inset = self.metrics.space_xxs();
        let target = self.metrics.hover_target();
        let react = Bounds::new(
            beside.origin + point(inset, inset),
            Size::new(target, target),
        );
        let dismiss = self.entity.clone();
        let strip = div()
            .id("quick-reactions")
            .when(cfg!(test), |el| {
                el.debug_selector(|| "quick-reactions".into())
            })
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(move |event, window, cx| {
                if event.button == MouseButton::Left && react.contains(&event.position) {
                    return;
                }
                dismiss.update(cx, |app, cx| {
                    app.close_reaction_picker(window, cx);
                });
            })
            .child(render_reaction_picker(
                &id,
                self.entity.clone(),
                self.metrics,
                cx,
            ));
        let mut strip = deferred(
            anchored()
                .anchor(anchor)
                .position(point(x, y))
                .snap_to_window_with_margin(self.metrics.space_md())
                .child(strip),
        )
        .with_priority(gpui_base::POPUP_PRIORITY)
        .into_any_element();
        strip.layout_as_root(Size::default(), window, cx);
        strip.prepaint_at(Point::default(), window, cx);
        strip
    }

    fn draw(&self, parts: &[Part], cx: &App) -> AnyElement {
        let metrics = self.metrics;
        let name = SharedString::from(format!("hover-icons-{}", self.ids.selection_key));
        let held = self.held;
        div()
            .id(name.clone())
            .when(cfg!(test), move |el| {
                el.debug_selector(move || {
                    if held {
                        format!("{name}-held")
                    } else {
                        name.to_string()
                    }
                })
            })
            .flex()
            .items_center()
            .gap(metrics.space_xxs())
            .p(metrics.space_xxs())
            // Bare on the plain page. On a picture they would get lost.
            .when(
                liquid_glass::clear(cx) || cx.product().wallpaper.image().is_some(),
                |el| {
                    el.rounded_full()
                        .bg(cx.theme().popover)
                        .map(|el| liquid_glass::glass_panel(el, Surface::Bubble, cx))
                },
            )
            // Twice quickly between two buttons is not a reply to the message.
            .on_click(|_, _, cx| cx.stop_propagation())
            .when(!held, |el| {
                el.invisible()
                    .group_hover(self.ids.group.clone(), |style| style.visible())
            })
            .children(parts.iter().map(|part| match part {
                Part::React => self.react(cx),
                Part::Reply => self.reply(cx),
            }))
            .into_any_element()
    }
}

impl Element for HoverIcons {
    type RequestLayoutState = ();
    /// The icons, and the quick reactions while they are open.
    type PrepaintState = Vec<AnyElement>;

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
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = Style {
            position: Position::Absolute,
            inset: Edges::all(Pixels::ZERO.into()),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        row: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let Some(bubble) = self.bubble.get() else {
            return Vec::new();
        };
        // The list keeps the rows it has drawn, and takes along everything in
        // them that can be pressed on each frame it scrolls. So only the row
        // under the pointer has the icons.
        if !self.held && !is_wanted(row, window) {
            let mut waiting = waiting(self.ids.group.clone(), window, cx);
            waiting.prepaint_at(row.origin, window, cx);
            return vec![waiting];
        }
        let gap = self.metrics.space_md();
        let parts = fitting(
            self.answers,
            room(bubble, row, self.on_the_right(), gap),
            self.metrics,
        );
        if parts.is_empty() {
            return Vec::new();
        }
        let mut icons = self.draw(&parts, cx);
        let size = icons.layout_as_root(
            Size {
                width: AvailableSpace::MaxContent,
                height: AvailableSpace::MaxContent,
            },
            window,
            cx,
        );
        let seen = self
            .in_sight
            .get()
            .unwrap_or_else(|| window.content_mask().bounds);
        let at = origin(bubble, seen, size, self.on_the_right(), gap);
        icons.prepaint_at(at, window, cx);
        let mut drawn = vec![icons];
        if self.picker_open && !self.picker_full && seen.intersects(&bubble) {
            drawn.push(self.strip(Bounds::new(at, size), seen, window, cx));
        }
        drawn
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        drawn: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        for piece in drawn {
            piece.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::metrics::Density;
    use gpui::{px, size};
    use velo_core::{MessageStatus, SystemNotice, fixtures};

    const CHAT: &str = "peer@example.invalid";
    fn metrics() -> Metrics {
        Metrics::new(16.0, Density::Comfortable)
    }

    fn received() -> ChatMessage {
        fixtures::message("ONE", CHAT, "hi")
    }

    const BOTH: Answers = Answers {
        react: true,
        reply: true,
    };
    const NEITHER: Answers = Answers {
        react: false,
        reply: false,
    };

    #[test]
    fn only_what_can_be_answered_offers_an_answer() {
        assert_eq!(answers(&received(), CHAT, None), BOTH);
        assert_eq!(answers(&received(), "1@newsletter", None), NEITHER);
        assert_eq!(
            answers(&received(), CHAT, Some(PostingBlock::AdminsOnly)),
            Answers {
                react: true,
                reply: false
            },
            "members react where only admins write"
        );
        assert_eq!(
            answers(&received(), CHAT, Some(PostingBlock::NotMember)),
            NEITHER
        );

        let mut deleted = received();
        deleted.revoked = true;
        assert_eq!(answers(&deleted, CHAT, None), NEITHER);

        let mut notice = received();
        notice.system = Some(SystemNotice::GroupChanged("Renamed".into()));
        assert_eq!(answers(&notice, CHAT, None), NEITHER);

        let mut own = received();
        own.is_from_me = true;
        for (status, expected) in [
            (MessageStatus::Pending, NEITHER),
            (MessageStatus::Failed, NEITHER),
            (MessageStatus::Sent, BOTH),
            (MessageStatus::Read, BOTH),
        ] {
            own.status = status;
            assert_eq!(answers(&own, CHAT, None), expected, "{status:?}");
        }
    }

    #[test]
    fn a_message_has_the_icons_it_can_use_and_has_room_for() {
        let metrics = metrics();
        let gutter = gutter_width(metrics);
        assert_eq!(fitting(BOTH, gutter, metrics), [Part::React, Part::Reply]);
        assert_eq!(fitting(BOTH, gutter - px(4.), metrics), []);
        assert_eq!(fitting(NEITHER, gutter, metrics), []);
        let only_react = Answers {
            react: true,
            reply: false,
        };
        assert_eq!(fitting(only_react, gutter, metrics), [Part::React]);
    }

    #[test]
    fn it_stands_beside_the_bubble_and_stays_in_reach_of_a_tall_one() {
        let icons = size(px(120.), px(42.));
        let gap = px(8.);
        let row = Bounds::new(point(px(0.), px(0.)), size(px(600.), px(2000.)));
        let seen = Bounds::new(point(px(0.), px(0.)), size(px(600.), px(500.)));
        let short = Bounds::new(point(px(100.), px(50.)), size(px(80.), px(38.)));
        assert_eq!(
            origin(short, seen, icons, false, gap),
            point(px(188.), px(48.))
        );
        assert_eq!(
            origin(short, seen, icons, true, gap),
            point(px(-28.), px(48.))
        );
        assert_eq!(room(short, row, false, gap), px(412.));
        assert_eq!(room(short, row, true, gap), px(92.));

        let tall = Bounds::new(point(px(0.), px(50.)), size(px(300.), px(300.)));
        assert_eq!(origin(tall, seen, icons, false, gap).y, px(308.));
        let past_the_edge = Bounds::new(point(px(0.), px(50.)), size(px(300.), px(900.)));
        assert_eq!(origin(past_the_edge, seen, icons, false, gap).y, px(450.));
        let barely_seen = Bounds::new(point(px(0.), px(480.)), size(px(300.), px(900.)));
        assert_eq!(origin(barely_seen, seen, icons, false, gap).y, px(480.));
    }
}
