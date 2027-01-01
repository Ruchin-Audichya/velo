//! Which microphone and speaker the call uses, chosen without leaving it.
use super::*;
use crate::components::ProductIcon;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Icon, IconName, Sizable as _};
use velo_core::{CallDevice, CallDevicePreferences};

pub(super) fn menu(
    app: &WhatsAppApp,
    entity: &Entity<WhatsAppApp>,
    setting: Setting,
    ink: &Ink,
    cx: &App,
) -> AnyElement {
    let m = setting.metrics;
    let close = entity.clone();
    let refresh = entity.clone();
    let test = entity.clone();
    let busy = app.call_device_busy(cx);
    let ready = app.call_device_preferences_ready(cx);
    let preferences = app.call_device_preferences(cx);
    let inventory = app.call_device_inventory(cx);
    let status = if busy {
        crate::tr!(Loading).to_string()
    } else {
        app.call_device_status(cx)
    };
    let choices = |devices: &[CallDevice],
                   id: &'static str,
                   chosen: &Option<String>,
                   choose: fn(&mut CallDevicePreferences, Option<String>)| {
        let options = std::iter::once((None, crate::tr!(SystemDefault).to_string())).chain(
            devices
                .iter()
                .map(|d| (Some(d.id.clone()), d.label.clone())),
        );
        options
            .enumerate()
            .map(|(index, (device, name))| {
                let entity = entity.clone();
                let selected = *chosen == device;
                let mut next = preferences.clone();
                choose(&mut next, device);
                Button::new((id, index))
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
                    .child(
                        // The mark keeps its room on every row, so the names
                        // stay in one column.
                        div()
                            .size(m.icon_small())
                            .flex_shrink_0()
                            .when(selected, |el| {
                                el.child(Icon::new(IconName::Check).size(m.icon_small()))
                            }),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    // Choosing what is already chosen is how a call that had
                    // to leave a headset goes back to it.
                    .on_click(move |_, _, cx| {
                        entity.update(cx, |app, cx| app.save_call_devices(next.clone(), cx))
                    })
            })
            .collect::<Vec<_>>()
    };
    let title = |icon: ProductIcon, text: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(m.space_sm())
            .px(m.space_sm())
            .py(m.space_xs())
            .text_size(m.text_meta())
            .text_color(cx.theme().muted_foreground)
            .child(Icon::new(icon).size(m.icon_small()))
            .child(text)
    };
    let microphones = choices(
        inventory.map_or(&[][..], |i| &i.microphones),
        "live-mic",
        &preferences.microphone,
        |p, id| p.microphone = id,
    );
    let speakers = choices(
        inventory.map_or(&[][..], |i| &i.speakers),
        "live-speaker",
        &preferences.speaker,
        |p, id| p.speaker = id,
    );
    setting
        .piece(setting.u(22.), ink)
        .debug_selector(|| "live-input-menu".into())
        .w(setting.u(272.))
        .flex()
        .flex_col()
        .text_color(ink.strong)
        .p(m.space_md())
        .gap(m.space_xs())
        .child(
            div()
                .id("call-device-choices")
                .max_h(m.scaled(230.))
                .overflow_y_scroll()
                .child(title(ProductIcon::Mic, crate::tr!(Microphone)))
                .children(microphones)
                .child(title(ProductIcon::Volume, crate::tr!(Speaker)))
                .children(speakers),
        )
        .when(!status.is_empty(), |el| {
            el.child(
                div()
                    .px(m.space_sm())
                    .text_size(m.text_meta())
                    .text_color(cx.theme().muted_foreground)
                    .child(status),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(m.space_xs())
                .pt(m.space_xs())
                .border_t_1()
                .border_color(cx.theme().border)
                .child(
                    Button::new("test-live-speaker")
                        .ghost()
                        .small()
                        .label(crate::tr!(TestSpeaker))
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            test.update(cx, |app, cx| app.test_call_speaker(cx))
                        }),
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
                .child(div().flex_1())
                .child(
                    Button::new("close-mics")
                        .ghost()
                        .small()
                        .icon(IconName::Close)
                        .accessibility_label(crate::tr!(Close))
                        .on_click(move |_, _, cx| {
                            close.update(cx, |app, cx| app.show_call_devices(false, cx))
                        }),
                ),
        )
        .into_any_element()
}
