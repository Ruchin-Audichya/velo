//! The main target always mutes. Hover or activate the chevron to route input.
use super::*;
use crate::theme::liquid_glass::{self, Surface};
use gpui_component::Disableable as _;

pub(super) fn control(
    entity: Entity<WhatsAppApp>,
    muted: bool,
    m: Metrics,
) -> impl IntoElement + use<> {
    let hover = entity.clone();
    let mute = entity.clone();
    div()
        .id("call-mic-group")
        .debug_selector(|| "call-mic-group".into())
        .relative()
        .flex_shrink_0()
        .on_hover(move |over, _, cx| {
            if *over {
                hover.update(cx, |app, cx| app.show_microphones(true, cx));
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
                if muted {
                    crate::tr!(Unmute)
                } else {
                    crate::tr!(Mute)
                },
                m.call_control(),
            )
            .selected(muted)
            .cursor_pointer()
            .on_click(move |_, _, cx| mute.update(cx, |app, cx| app.toggle_call_muted(cx))),
        )
        .child(
            div()
                .absolute()
                .right(-m.space_xs())
                .top(-m.space_xs())
                .child(
                    Button::new("call-choose-input")
                        .icon(IconName::ChevronUp)
                        .small()
                        .rounded_full()
                        .accessibility_label(crate::tr!(Microphone))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |app, cx| app.show_microphones(true, cx))
                        }),
                ),
        )
}

pub(super) fn menu(
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    m: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let close = entity.clone();
    let refresh = entity.clone();
    let busy = app.call_device_busy(cx);
    let ready = app.call_device_preferences_ready(cx);
    let preferences = app.call_device_preferences(cx);
    let mut options = vec![(None, crate::tr!(SystemDefault).to_string())];
    if let Some(inventory) = app.call_device_inventory(cx) {
        options.extend(
            inventory
                .microphones
                .iter()
                .map(|d| (Some(d.id.clone()), d.label.clone())),
        );
    }
    let status = if busy {
        crate::tr!(Loading).to_string()
    } else {
        app.call_device_status(cx)
    };
    let menu = div()
        .id("live-input-menu")
        .debug_selector(|| "live-input-menu".into())
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .w_full()
        .flex()
        .flex_col()
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .rounded(m.radius_lg())
        .shadow_lg()
        .p(m.space_sm())
        .gap(m.space_xs())
        .child(
            div()
                .flex()
                .items_center()
                .gap(m.space_sm())
                .px(m.space_sm())
                .child(
                    div()
                        .size(m.space_md())
                        .rounded_full()
                        .bg(cx.theme().success),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(m.text_secondary())
                        .child(crate::tr!(Microphone)),
                )
                .child(
                    Button::new("refresh-mics")
                        .ghost()
                        .small()
                        .label(crate::tr!(GroupRefresh))
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            refresh.update(cx, |app, cx| app.refresh_call_devices(cx))
                        }),
                )
                .child(
                    Button::new("close-mics")
                        .ghost()
                        .small()
                        .icon(IconName::Close)
                        .accessibility_label(crate::tr!(Close))
                        .on_click(move |_, _, cx| {
                            close.update(cx, |app, cx| app.show_microphones(false, cx))
                        }),
                ),
        )
        .child(
            div()
                .id("input-choices")
                .max_h(m.scaled(128.))
                .overflow_y_scroll()
                .children(options.into_iter().enumerate().map(|(idx, (id, name))| {
                    let entity = entity.clone();
                    let selected = preferences.microphone == id;
                    let mut next = preferences.clone();
                    next.microphone = id;
                    Button::new(("live-mic", idx))
                        .ghost()
                        .w_full()
                        .small()
                        .justify_start()
                        .when(selected, |b| {
                            b.bg(cx.theme().primary.opacity(0.18))
                                .text_color(cx.theme().foreground)
                        })
                        .toggled(selected)
                        .disabled(!ready || busy)
                        .accessibility_label(name.clone())
                        .when(selected, |b| b.icon(IconName::Check))
                        .child(div().flex_1().min_w_0().truncate().child(name))
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |app, cx| {
                                if selected {
                                    app.show_microphones(false, cx);
                                } else {
                                    app.save_call_devices(next.clone(), cx);
                                }
                            })
                        })
                })),
        )
        .when(!status.is_empty(), |el| {
            el.child(
                div()
                    .text_size(m.text_meta())
                    .text_color(cx.theme().muted_foreground)
                    .child(status),
            )
        });
    div()
        .absolute()
        .bottom(m.call_control() + m.space_xl() * 2. + m.space_lg())
        .left(m.space_md())
        .right(m.space_md())
        .child(liquid_glass::glass_panel(menu, Surface::Popover, cx))
}
