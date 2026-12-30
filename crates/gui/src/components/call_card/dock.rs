//! The row of buttons under the card, the same in every call.
//!
//! It is what the hand learns: the microphone, the camera, the sound and the
//! way out stay where they were when a call gains a picture.

use super::*;
use crate::components::ProductIcon;
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_component::{Disableable as _, Icon};
use velo_core::ActiveCall;

const BUTTON: f32 = 36.;
pub(super) const HEIGHT: f32 = BUTTON + 12.;

/// `call` is the one that is on. Before there is one, only the devices can be
/// chosen and the call ended.
pub(super) fn dock(
    call: Option<&ActiveCall>,
    app: &WhatsAppApp,
    entity: &Entity<WhatsAppApp>,
    setting: Setting,
    ink: &Ink,
    cx: &App,
) -> Div {
    // What this window asked for, which the state may not have caught up
    // with: a camera takes seconds to open, and a button that stayed unlit
    // for all of them reads as a click that did nothing.
    let camera_on = app.call_video_showing(cx);
    let asked = app.call_video_requested(cx) && !camera_on;
    let muted = call.is_some_and(|call| call.muted);
    let unheard =
        call.is_some_and(|call| line::of(call, app, cx).matter == Some(line::Matter::Unheard));
    let menu = app.call_card(cx).device_menu;
    let plain = (ink.raised, ink.strong);
    let lit = (ink.strong, ink.ground);

    let microphone = {
        let (press, list) = (entity.clone(), entity.clone());
        let look = if unheard {
            (ink.warn, gpui::black().opacity(0.85))
        } else if muted {
            lit
        } else {
            plain
        };
        let label = if unheard {
            crate::tr!(ChooseMicrophone)
        } else if muted {
            crate::tr!(Unmute)
        } else {
            crate::tr!(Mute)
        };
        let icon = if muted {
            ProductIcon::MicOff
        } else {
            ProductIcon::Mic
        };
        let button = round("call-mute", icon, label, look, setting, cx)
            .disabled(call.is_none())
            .on_click(move |_, _, cx| {
                press.update(cx, |app, cx| {
                    // Muting one that hears nothing helps nobody.
                    if unheard {
                        app.show_call_devices(!menu, cx);
                    } else {
                        app.toggle_call_muted(cx);
                    }
                })
            });
        div()
            .debug_selector(|| "call-mute".into())
            .on_mouse_down(gpui::MouseButton::Right, move |_, _, cx| {
                list.update(cx, |app, cx| app.show_call_devices(!menu, cx));
            })
            .child(button)
    };
    let camera = {
        let entity = entity.clone();
        let (look, label) = match (camera_on, asked) {
            (true, _) => (lit, crate::tr!(TurnTheCameraOff)),
            // Turning ours on is how their wish is answered.
            (false, true) => (
                (ink.good, gpui::white()),
                crate::tr!(TheyAskedForVideoTurnTheCameraOn),
            ),
            (false, false) => (plain, crate::tr!(TurnTheCameraOn)),
        };
        let icon = if camera_on || asked {
            ProductIcon::Video
        } else {
            ProductIcon::VideoOff
        };
        round("call-camera", icon, label, look, setting, cx)
            .disabled(call.is_none())
            .on_click(move |_, _, cx| entity.update(cx, |app, cx| app.toggle_call_video(cx)))
    };
    let sound = {
        let entity = entity.clone();
        let look = if menu { lit } else { plain };
        round(
            "call-speaker",
            ProductIcon::Volume,
            crate::tr!(ChooseSpeaker),
            look,
            setting,
            cx,
        )
        .on_click(move |_, _, cx| entity.update(cx, |app, cx| app.show_call_devices(!menu, cx)))
    };
    let label = if call.is_some() {
        crate::tr!(EndCall)
    } else {
        crate::tr!(Cancel)
    };
    let end = {
        let entity = entity.clone();
        end(
            setting.u(BUTTON * 1.35),
            setting.u(BUTTON),
            label,
            setting,
            ink,
            cx,
        )
        .on_click(move |_, _, cx| entity.update(cx, |app, cx| app.hang_up(cx)))
    };
    setting
        .piece(setting.u(BUTTON / 2. + 6.), ink)
        .debug_selector(|| "call-dock".into())
        // A press here is never the start of moving the card.
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .flex()
        .flex_none()
        .items_center()
        .gap(setting.u(6.))
        .p(setting.u(6.))
        .child(microphone)
        .child(camera)
        .child(div().debug_selector(|| "call-speaker".into()).child(sound))
        .child(div().debug_selector(|| "call-end".into()).child(end))
}

/// A handset lying down: the end of a call, or a no to one.
pub(super) fn end(
    width: Pixels,
    height: Pixels,
    label: &'static str,
    setting: Setting,
    ink: &Ink,
    cx: &App,
) -> Button {
    let icon = Icon::new(ProductIcon::Phone).rotate(gpui::radians(2.356));
    key(
        "call-end",
        icon.size(setting.u(17.)),
        label,
        (ink.bad, gpui::white()),
        setting,
        cx,
    )
    .w(width)
    .h(height)
}

pub(super) fn round(
    id: &'static str,
    icon: ProductIcon,
    label: &'static str,
    look: (Hsla, Hsla),
    setting: Setting,
    cx: &App,
) -> Button {
    let icon = Icon::new(icon).size(setting.u(17.));
    key(id, icon, label, look, setting, cx)
        .w(setting.u(BUTTON))
        .h(setting.u(BUTTON))
}

/// A button in its own colours: the ground, and what is on it.
pub(super) fn key(
    id: &'static str,
    icon: Icon,
    label: &'static str,
    (ground, on): (Hsla, Hsla),
    setting: Setting,
    cx: &App,
) -> Button {
    Button::new(id)
        .custom(
            ButtonCustomVariant::new(cx)
                .color(ground)
                .foreground(on)
                .hover(ground.blend(on.opacity(0.14)))
                .active(ground.blend(on.opacity(0.24))),
        )
        // At rest a custom button shows a fifth of its colour.
        .bg(ground)
        .p_0()
        .flex_none()
        .rounded_full()
        .cursor_pointer()
        .accessibility_label(label)
        // On the desktop the words would lie outside of the window's shape.
        .when(!setting.desktop, |button| button.tooltip(label))
        .child(icon.text_color(on))
}
