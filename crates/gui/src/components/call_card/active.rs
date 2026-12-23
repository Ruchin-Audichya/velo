//! Connected audio call and shared live header.

use gpui::{App, Entity, InteractiveElement as _, IntoElement, ParentElement, Styled, div};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{IconName, Sizable as _};

use crate::app::WhatsAppApp;
use crate::components::parts;
use crate::components::{Avatar, ProductIcon};
use crate::theme::Metrics;
use velo_core::ActiveCall;

/// The header and window controls for a live call.
pub fn live_header(
    label: String,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    maximized: bool,
    cx: &App,
) -> impl IntoElement + use<> {
    let minimize_entity = entity.clone();
    let maximize_entity = entity;

    div()
        .flex()
        .debug_selector(|| "call-live-header".into())
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .px(metrics.space_xl())
        .py(metrics.space_md())
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex()
                .min_w_0()
                .flex_1()
                .items_center()
                .gap(metrics.space_md())
                .font_features(crate::components::parts::tabular())
                .text_size(metrics.text_meta())
                .text_color(cx.theme().primary)
                .child(
                    div()
                        .size(metrics.dot())
                        .rounded_full()
                        .bg(cx.theme().primary),
                )
                .child(parts::one_line().child(label)),
        )
        .child(
            div()
                .flex()
                .gap(metrics.space_xxs())
                .flex_shrink_0()
                .child(
                    Button::new("call-maximize")
                        .icon(if maximized {
                            IconName::Minimize
                        } else {
                            IconName::Maximize
                        })
                        .ghost()
                        .xsmall()
                        .tooltip(if maximized {
                            crate::tr!(RestoreCallView)
                        } else {
                            crate::tr!(MaximizeCallView)
                        })
                        .cursor_pointer()
                        .on_click(move |_, _window, cx| {
                            maximize_entity.update(cx, |app, cx| app.toggle_call_maximized(cx));
                        }),
                )
                .child(
                    Button::new("call-minimize")
                        .icon(ProductIcon::MinimizeCard)
                        .ghost()
                        .xsmall()
                        .tooltip(crate::tr!(Minimise))
                        .cursor_pointer()
                        .on_click(move |_, _window, cx| {
                            minimize_entity.update(cx, |app, cx| app.set_call_minimized(true, cx));
                        }),
                ),
        )
}

pub fn active_audio(
    call: &ActiveCall,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    maximized: bool,
    app: &WhatsAppApp,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_col()
        .child(live_header(
            crate::tr!(OnCall).to_string(),
            entity.clone(),
            metrics,
            maximized,
            cx,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(metrics.space_lg())
                .px(metrics.space_xl())
                .py(metrics.space_xl())
                .child(speaking_avatar(call, app, metrics, cx))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(metrics.space_xs())
                        .child(
                            div()
                                .max_w_full()
                                .truncate()
                                .text_size(metrics.text_heading())
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(cx.theme().foreground)
                                .child(call.peer_name.clone()),
                        )
                        .child(
                            // Tabular so the digits do not jitter as the
                            // seconds tick.
                            div()
                                .font_features(parts::tabular())
                                // The number the person on a call is actually
                                // looking for, so it is not set at the size of
                                // a timestamp.
                                .text_size(metrics.text_strong())
                                .text_color(cx.theme().primary)
                                .child(call.elapsed_label()),
                        ),
                )
                .children(super::dock::unheard_notice(
                    call,
                    entity.clone(),
                    app,
                    metrics,
                    cx,
                ))
                .child(super::dock::microphone_state(
                    call,
                    entity.clone(),
                    app,
                    metrics,
                    cx,
                ))
                .child(super::dock::dock(call, entity, app, metrics, cx)),
        )
}

/// The person on the other end, ringed while they are talking.
///
/// The ring keeps its room when it is quiet, so nothing around it moves with
/// their voice.
fn speaking_avatar(
    call: &ActiveCall,
    app: &WhatsAppApp,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let level = app
        .call_audio(cx)
        .map_or(0., |status| f32::from(status.speaker_level) / 100.);
    div()
        .p(metrics.space_sm())
        .rounded_full()
        .bg(cx.theme().primary.opacity(0.45 * level))
        .child(
            Avatar::new(
                call.peer_jid.clone(),
                &call.peer_name,
                metrics.avatar_call() * 1.25,
            )
            .on(cx.theme().secondary),
        )
}
