//! The message context menu, as the two cards WhatsApp draws: a floating
//! reaction pill over a plain list of commands.
//!
//! The library's `context_menu` builds one card and nothing else, so the
//! bubble hands the list over here instead of rendering it in place. The card
//! lives at window level, which is what lets the pill sit above it while the
//! pair still snaps to the window edge as one block.

use crate::theme::ActiveProductTheme as _;
use gpui_component::ActiveTheme as _;
use std::rc::Rc;

use gpui::{
    Context, DismissEvent, Entity, FocusHandle, Focusable as _, Pixels, Point, Subscription, Window,
};
use gpui_component::menu::PopupMenu;

use super::WhatsAppApp;
use crate::theme::Metrics;

#[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
thread_local! {
    pub(crate) static REVIEW_MENU:std::cell::RefCell<Option<MenuBuilder>>=const{std::cell::RefCell::new(None)};
}
/// What a bubble hands over with a right-click. It captures the row's flags
/// and returns the list the menu used to build inline.
pub type MenuBuilder = Rc<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

/// One open message menu, and where it was asked for.
pub struct MessageMenu {
    pub message_id: String,
    /// Where the right-click landed, in window coordinates. The list starts
    /// there and the pill floats just above it.
    pub position: Point<Pixels>,
    pub menu: Entity<PopupMenu>,
    /// Where focus goes when the menu closes, unless an entry moved it
    /// somewhere of its own (a picker's search box, for one).
    previous_focus: Option<FocusHandle>,
    _subscription: Subscription,
}

impl WhatsAppApp {
    pub(crate) fn open_message_menu(
        &mut self,
        message_id: &str,
        position: Point<Pixels>,
        builder: MenuBuilder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A second right-click replaces the first card rather than stacking.
        self.dismiss_message_menu(window, cx);
        let previous_focus = window.focused(cx);
        let metrics = cx.product().metrics;
        let viewport = window.viewport_size();
        let margin = metrics.space_md() * 2.;
        let width = action_width(metrics).min(viewport.width - margin);
        let height = viewport.height - margin - lift(metrics);
        let menu = PopupMenu::build(window, cx, move |menu, window, cx| {
            builder(menu, window, cx)
                .scrollable(true)
                .min_w(width)
                .max_w((width + metrics.touch_target() * 2.).min(viewport.width - margin))
                .max_h(height.max(metrics.touch_target()))
        });
        menu.focus_handle(cx).focus(window, cx);
        let subscription =
            cx.subscribe_in(&menu, window, |app, _, _: &DismissEvent, window, cx| {
                app.dismiss_message_menu(window, cx);
            });
        self.message_menu = Some(MessageMenu {
            message_id: message_id.to_string(),
            position,
            menu,
            previous_focus,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Close the list, and give focus back unless an entry already gave it
    /// to something else.
    pub(super) fn dismiss_message_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.message_menu.take() else {
            return;
        };
        let menu_focused = menu
            .menu
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx);
        if (menu_focused || window.focused(cx).is_none())
            && let Some(focus) = menu.previous_focus
        {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// The Escape path: true when there was a menu to close.
    pub(super) fn close_message_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.message_menu.is_none() {
            return false;
        }
        self.dismiss_message_menu(window, cx);
        true
    }

    /// A press on one of the pill's emojis.
    ///
    /// The menu behind the pill dismisses itself on any press outside its own
    /// card, so this reacts on the press itself rather than waiting for the
    /// release that would never reach a card already gone.
    pub(crate) fn react_from_message_menu(
        &mut self,
        message_id: &str,
        emoji: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_message_menu(window, cx);
        self.toggle_reaction(message_id, emoji, window, cx);
    }

    /// The pill's "+": the full emoji grid replaces the menu under the bubble.
    pub(crate) fn open_reaction_grid_from_menu(
        &mut self,
        message_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_message_menu(window, cx);
        self.open_full_reaction_picker(message_id, window, cx);
    }
}

/// Use one footprint for both cards. Link labels can expand the list.
pub(crate) fn action_width(metrics: Metrics) -> Pixels {
    metrics.touch_target() * 5.75
}

fn lift(metrics: Metrics) -> Pixels {
    crate::components::message_bubble::reaction_pill_height(metrics) + metrics.space_sm()
}

/// Keep the native menu in charge of focus, keyboard commands, and submenus.
/// Its own shadow already paints an inset ring. A second outline here would
/// double that edge and cut across the rounded corners.
pub(super) fn render(
    menu: &MessageMenu,
    app: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &gpui::App,
) -> gpui::AnyElement {
    use gpui::{IntoElement as _, ParentElement as _, Styled as _, anchored, deferred, div, point};

    let pill =
        crate::components::message_bubble::render_reaction_pill(&menu.message_id, app, metrics, cx);
    let pair = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(metrics.space_sm())
        .child(pill)
        .child(
            div()
                .rounded(cx.theme().radius)
                .bg(cx.theme().popover.alpha(1.0))
                .child(menu.menu.clone()),
        );
    let pair = if cx.reduce_motion() {
        pair.into_any_element()
    } else {
        crate::motion::swap_in(
            pair,
            gpui::SharedString::from(format!("message-menu-in-{}", menu.message_id)),
        )
        .into_any_element()
    };
    deferred(
        anchored()
            .position(menu.position)
            .offset(point(Pixels::default(), -lift(metrics)))
            .snap_to_window_with_margin(metrics.space_md())
            .child(pair),
    )
    .with_priority(gpui_base::POPUP_PRIORITY)
    .into_any_element()
}
