//! What a message was sent from: a small mark before its time.

use gpui::{
    Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, div,
};
use gpui_component::{Icon, tooltip::Tooltip};
use velo_core::SenderDevice;

use crate::components::ProductIcon;
use crate::theme::Metrics;

/// The device in words, for the tooltip, a screen reader and Message info.
pub(crate) fn sender_device_label(device: SenderDevice) -> &'static str {
    match device {
        SenderDevice::Android => crate::tr!(SentFromAndroid),
        SenderDevice::Apple => crate::tr!(SentFromApple),
        SenderDevice::Computer => crate::tr!(SentFromComputer),
    }
}

/// The mark, in the time's own ink and a step quieter than it.
pub(super) fn render_sender_device(
    device: SenderDevice,
    message_id: &str,
    ink: Hsla,
    metrics: Metrics,
) -> impl IntoElement + use<> {
    let icon = match device {
        SenderDevice::Android => ProductIcon::DeviceAndroid,
        SenderDevice::Apple => ProductIcon::DeviceApple,
        SenderDevice::Computer => ProductIcon::DeviceComputer,
    };
    let label = sender_device_label(device);
    let id: SharedString = format!("device-{message_id}").into();
    let selector = id.clone();
    div()
        .id(id)
        .debug_selector(move || selector.to_string())
        .flex_shrink_0()
        .role(Role::Image)
        .aria_label(label)
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        .child(
            Icon::from(icon)
                .size(metrics.text_micro())
                .text_color(ink.opacity(0.8)),
        )
}
