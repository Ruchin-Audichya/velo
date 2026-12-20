//! Keep the native button's hit area, keyboard handling and focus ring fixed.
//! Only its glyph compresses. Releasing outside also recovers the glyph.
use gpui::{App, Entity, IntoElement, MouseButton, Pixels, RenderOnce, Window, div, prelude::*};
use gpui_component::{ActiveTheme as _, Icon, button::Button};

#[derive(IntoElement)]
pub(super) struct CommandButton {
    pub id: &'static str,
    pub button: Button,
    pub icon: Icon,
    pub frame: Pixels,
    pub enabled: bool,
    pub primary: bool,
}

fn press(state: &Entity<bool>, value: bool, cx: &mut App) {
    if *state.read(cx) != value {
        state.update(cx, |down, cx| {
            *down = value;
            cx.notify();
        });
    }
}

impl RenderOnce for CommandButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let frame = self.frame;
        let glyph = frame * 0.5;
        let button =
            self.button
                .size(frame)
                .rounded_full()
                .when(self.primary && self.enabled, |button| {
                    // Inset highlight on the light-facing edge of the filled surface.
                    button
                        .border_1()
                        .border_color(cx.theme().foreground.opacity(0.12))
                        .shadow_sm()
                });
        let button = if self.enabled {
            crate::theme::liquid_glass::command(button, self.primary, cx)
        } else {
            button
        };
        if !self.enabled || !crate::motion::continuous(crate::motion::level()) || cx.reduce_motion()
        {
            return button.child(self.icon.size(glyph)).into_any_element();
        }
        let state = window.use_keyed_state(self.id, cx, |_, _| false);
        let down = state.clone();
        let up = state.clone();
        let pressed = *state.read(cx);
        let face = crate::motion::transition_with(
            crate::motion::Profile::Interactive,
            self.icon,
            gpui::SharedString::from(format!("{}-face", self.id)),
            pressed,
            move |icon, t| icon.size(glyph * (1. - 0.14 * t)),
        );
        let surface = crate::motion::transition_with(
            crate::motion::Profile::Interactive,
            button.child(face),
            gpui::SharedString::from(format!("{}-depth", self.id)),
            pressed,
            move |button, t| button.relative().top(frame * (0.028 * t)),
        );
        div()
            .size(frame)
            .flex_shrink_0()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| press(&down, true, cx))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| press(&up, false, cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| press(&state, false, cx))
            .child(surface)
            .into_any_element()
    }
}
