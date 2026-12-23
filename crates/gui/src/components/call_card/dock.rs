//! The row of controls every live call ends in, with or without pictures.
//!
//! One dock for both, because it is what the hand learns: the camera, the
//! microphone, the speaker and the way out stay where they were when a call
//! gains a picture.

use super::*;
use gpui::Pixels;

const ACTIVE: f32 = 0.18;

pub(super) fn dock(
    call: &ActiveCall,
    entity: Entity<WhatsAppApp>,
    app: &WhatsAppApp,
    m: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    // What this window asked for, which the state may not have caught up
    // with: a camera takes seconds to open, and a control that stayed unlit
    // for all of them reads as a click that did nothing.
    let camera_on = app.call_video_showing(cx);
    let asked = app.call_video_requested(cx);
    let camera = entity.clone();
    let speaker = entity.clone();
    let end = entity.clone();
    let menu_open = app.call_card(cx).device_menu;

    div()
        .debug_selector(|| "call-dock".into())
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(m.space_sm())
        .p(m.space_sm())
        .rounded_full()
        .bg(cx.theme().foreground.opacity(0.07))
        .child(
            parts::icon_button(
                "call-camera",
                if camera_on {
                    ProductIcon::Video.into()
                } else {
                    ProductIcon::VideoOff.into()
                },
                match (camera_on, asked) {
                    (true, _) => crate::tr!(TurnTheCameraOff),
                    // Turning ours on is how their request is answered.
                    (false, true) => crate::tr!(TheyAskedForVideoTurnTheCameraOn),
                    (false, false) => crate::tr!(TurnTheCameraOn),
                },
                m.call_control(),
            )
            .selected(camera_on || asked)
            .cursor_pointer()
            .on_click(move |_, _, cx| camera.update(cx, |app, cx| app.toggle_call_video(cx))),
        )
        .child(microphone(entity, call.muted, menu_open, m, cx))
        .child(
            div()
                .debug_selector(|| "call-speaker".into())
                .rounded_full()
                .bg(cx.theme().foreground.opacity(0.07))
                .child(
                    Button::new("call-speaker")
                        .ghost()
                        .h(m.call_control())
                        .px(m.space_md())
                        .rounded_full()
                        .accessibility_label(crate::tr!(ChooseSpeaker))
                        .tooltip(crate::tr!(ChooseSpeaker))
                        .cursor_pointer()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(m.space_xs())
                                .child(Icon::new(ProductIcon::Volume))
                                .child(chevron(menu_open, m)),
                        )
                        .on_click(move |_, _, cx| {
                            speaker.update(cx, |app, cx| app.show_call_devices(!menu_open, cx))
                        }),
                ),
        )
        .child(
            Button::new("call-end")
                .icon(ProductIcon::PhoneOff)
                .danger()
                .accessibility_label(crate::tr!(EndCall))
                .tooltip(crate::tr!(EndCall))
                .h(m.call_control())
                .w(m.call_control() * 1.35)
                .rounded_full()
                .cursor_pointer()
                .on_click(move |_, _, cx| end.update(cx, |app, cx| app.hang_up(cx))),
        )
}

fn chevron(open: bool, m: Metrics) -> Icon {
    Icon::new(if open {
        IconName::ChevronDown
    } else {
        IconName::ChevronUp
    })
    .size(m.icon_small())
}

/// The main target always mutes. Hovering it or pressing the chevron beside
/// it shows which microphone is in use and the others there are.
fn microphone(
    entity: Entity<WhatsAppApp>,
    muted: bool,
    menu_open: bool,
    m: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let hover = entity.clone();
    let mute = entity.clone();
    let label = if muted {
        crate::tr!(Unmute)
    } else {
        crate::tr!(Mute)
    };
    div()
        .id("call-mic-group")
        .debug_selector(|| "call-mic-group".into())
        .flex()
        .items_center()
        .flex_shrink_0()
        .rounded_full()
        .bg(cx.theme().foreground.opacity(0.07))
        .when(muted, |el| el.bg(cx.theme().danger.opacity(ACTIVE)))
        .on_hover(move |over, _, cx| {
            if *over {
                hover.update(cx, |app, cx| app.show_call_devices(true, cx));
            }
        })
        .child(
            parts::icon_button(
                "call-mute",
                if muted {
                    ProductIcon::MicOff.into()
                } else {
                    ProductIcon::Mic.into()
                },
                label,
                m.call_control(),
            )
            .when(muted, |b| b.text_color(cx.theme().danger))
            .cursor_pointer()
            .on_click(move |_, _, cx| mute.update(cx, |app, cx| app.toggle_call_muted(cx))),
        )
        .child(
            Button::new("call-choose-input")
                .ghost()
                .h(m.call_control())
                .w(m.space_xxl())
                .px_0()
                .rounded_full()
                .accessibility_label(crate::tr!(ChooseMicrophone))
                .tooltip(crate::tr!(ChooseMicrophone))
                .cursor_pointer()
                .child(chevron(menu_open, m))
                .on_click(move |_, _, cx| {
                    entity.update(cx, |app, cx| app.show_call_devices(true, cx))
                }),
        )
}

/// Our own microphone, as it is: what it picks up, and which one it is.
///
/// The bars move with the microphone rather than decorating the card, so a
/// flat row while somebody talks is the call telling them they are not being
/// heard.
pub(super) fn microphone_state(
    call: &ActiveCall,
    entity: Entity<WhatsAppApp>,
    app: &WhatsAppApp,
    m: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    // Fixed, not random: the shape must be the same between two frames of
    // one level, or the bars shimmer on their own.
    const SHAPE: [f32; 5] = [0.55, 0.8, 1.0, 0.75, 0.5];
    let status = app.call_audio(cx);
    let level = match status {
        _ if call.muted => 0.,
        Some(status) => f32::from(status.microphone_level) / 100.,
        // Nobody measures it here, so nothing is claimed about it.
        None => 0.,
    };
    let full = m.icon_media();
    let colour = if call.muted {
        parts::faint(cx)
    } else {
        cx.theme().primary
    };
    let name = if call.muted {
        crate::tr!(YourMicrophoneIsMuted).to_string()
    } else {
        app.call_microphone_name(cx)
    };
    let tip = name.clone();
    div()
        .id("call-mic-state")
        .debug_selector(|| "call-mic-state".into())
        .max_w_full()
        .flex()
        .items_center()
        .gap(m.space_sm())
        .px(m.space_md())
        .h(m.touch_target() * 0.7)
        .rounded_full()
        .cursor_pointer()
        .hover(|el| el.bg(cx.theme().foreground.opacity(0.07)))
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .on_click(move |_, _, cx| entity.update(cx, |app, cx| app.show_call_devices(true, cx)))
        .child(
            div()
                .h(full)
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(m.space_xxs())
                .children(SHAPE.into_iter().map(move |shape| {
                    let height: Pixels = m.bar() + (full - m.bar()) * (level * shape);
                    div().w(m.bar()).h(height).rounded_full().bg(colour)
                })),
        )
        .child(
            parts::one_line()
                .text_size(m.text_meta())
                .text_color(parts::subtle(cx))
                .child(name),
        )
}

/// Said when an open microphone has delivered nothing but silence.
pub(super) fn unheard_notice(
    call: &ActiveCall,
    entity: Entity<WhatsAppApp>,
    app: &WhatsAppApp,
    m: Metrics,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let unheard = !call.muted
        && !app.call_card(cx).device_menu
        && app
            .call_audio(cx)
            .is_some_and(|status| status.unheard_ms >= crate::app::UNHEARD_AFTER_MS);
    unheard.then(|| {
        div()
            .debug_selector(|| "call-unheard".into())
            .w_full()
            .flex()
            .flex_col()
            .gap(m.space_xs())
            .p(m.space_md())
            .rounded(m.radius_lg())
            .bg(cx.theme().warning.opacity(ACTIVE))
            .text_size(m.text_secondary())
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(crate::tr!(YourMicrophoneIsSilent)),
            )
            .child(
                div()
                    .text_size(m.text_meta())
                    .child(crate::tr!(YourMicrophoneIsSilentHint)),
            )
            .child(
                div().flex().child(
                    Button::new("call-unheard-choose")
                        .small()
                        .outline()
                        .label(crate::tr!(ChooseMicrophone))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |app, cx| app.show_call_devices(true, cx))
                        }),
                ),
            )
    })
}
