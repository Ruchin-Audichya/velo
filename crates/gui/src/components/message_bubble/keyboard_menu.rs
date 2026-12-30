//! The way to a message's menu without a mouse.
//!
//! A bubble with links is a stop of the Tab key, and Enter opens its menu,
//! where the links can be opened and copied. The stop itself has no size: a
//! place that takes the focus on a click would take it from the message box.

use gpui::{
    App, Corners, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;

use super::rounded_corners;

type Open = Box<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub(super) struct KeyboardMenu {
    pub message_id: String,
    /// The bubble's, which the ring around it follows.
    pub corners: Corners<Pixels>,
    pub open: Open,
}

impl RenderOnce for KeyboardMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id: SharedString = format!("message-keys-{}", self.message_id).into();
        let focus = window
            .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle().tab_stop(true))
            .read(cx)
            .clone();
        let ringed = focus.is_focused(window) && window.last_input_was_keyboard();
        let open = self.open;
        rounded_corners(div(), self.corners)
            .absolute()
            .inset_0()
            .when(ringed, |el| el.border_2().border_color(cx.theme().primary))
            .child(
                div()
                    .id(id)
                    .size_0()
                    .track_focus(&focus)
                    .role(Role::Button)
                    .aria_label(crate::tr!(More))
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let held = event.keystroke.modifiers;
                        let opens = match event.keystroke.key.as_str() {
                            "enter" | "space" | "menu" => !held.modified(),
                            "f10" => held.shift,
                            _ => false,
                        };
                        if opens {
                            cx.stop_propagation();
                            open(window, cx);
                        }
                    }),
            )
    }
}
