//! The two stages before a call connects.
//!
//! Incoming and outgoing share a shape — avatar, name, what is happening —
//! and differ only in what can be done about it. Accept/decline is a real
//! decision with two outcomes, so it gets two buttons of equal weight;
//! cancelling a call you placed is one action, so it gets one. The old UI
//! gave both a red `Cancel`, which said the same word for leaving a call
//! unanswered and for hanging up on someone.

use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement as _,
    Styled, div,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Icon;
use gpui_component::button::{Button, ButtonVariants as _};
use velo_core::{IncomingCall, OutgoingCall};

use crate::app::WhatsAppApp;
use crate::components::parts;
use crate::components::{Avatar, ProductIcon};
use crate::theme::Metrics;

/// Somebody is calling.
pub fn incoming(
    call: &IncomingCall,
    entity: Entity<WhatsAppApp>,
    app: &WhatsAppApp,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let accept_entity = entity.clone();
    let decline_entity = entity.clone();
    let kind = if call.is_video {
        crate::tr!(IncomingVideoCall)
    } else {
        crate::tr!(IncomingVoiceCall)
    };

    body(metrics, cx)
        .child(pulsing_avatar(
            &call.caller_jid,
            &call.caller_name,
            metrics,
            cx,
        ))
        .child(identity(
            &call.caller_name,
            kind,
            call.is_video,
            metrics,
            cx,
        ))
        .child(
            // Two round buttons of equal size, red and green, the way every
            // phone answers a call: the choice reads before the words do.
            div()
                .w_full()
                .flex()
                .justify_center()
                .gap(metrics.space_xxl() * 2.0)
                .mt(metrics.space_md())
                .child(round_action(
                    "call-decline",
                    ProductIcon::PhoneOff,
                    crate::tr!(Decline),
                    cx.theme().danger,
                    metrics,
                    cx,
                    move |cx| decline_entity.update(cx, |app, cx| app.decline_call(cx)),
                ))
                .child(round_action(
                    "call-accept",
                    if call.is_video {
                        ProductIcon::Video
                    } else {
                        ProductIcon::Phone
                    },
                    crate::tr!(Accept),
                    cx.theme().success,
                    metrics,
                    cx,
                    move |cx| accept_entity.update(cx, |app, cx| app.accept_call(cx)),
                )),
        )
        .child(super::devices::opener(app, entity, metrics, cx))
        .child(hint(crate::tr!(EnterAcceptsEscDeclines), metrics, cx))
}

/// A large round call button with its word beneath, breathing gently so
/// the eye finds it while the call rings.
fn round_action(
    id: &'static str,
    icon: ProductIcon,
    label: impl Into<gpui::SharedString>,
    tint: gpui::Hsla,
    metrics: Metrics,
    cx: &App,
    on_press: impl Fn(&mut App) + 'static,
) -> gpui::AnyElement {
    let size = metrics.call_action_height() * 1.55;
    let foreground = cx.theme().foreground;
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(metrics.space_sm())
        .child(
            div()
                .id(id)
                .debug_selector(move || id.into())
                .size(size)
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(tint)
                .cursor_pointer()
                .shadow_lg()
                .hover(|style| style.opacity(0.88))
                .child(
                    Icon::new(icon)
                        .size(metrics.icon_media())
                        .text_color(gpui::white()),
                )
                .on_click(move |_, _, cx| on_press(cx)),
        )
        .child(
            div()
                .text_size(metrics.text_small())
                .text_color(foreground)
                .child(label.into()),
        )
        .into_any_element()
}

/// We are calling out.
pub fn outgoing(
    call: &OutgoingCall,
    entity: Entity<WhatsAppApp>,
    app: &WhatsAppApp,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let cancel_entity = entity.clone();
    let status = crate::i18n::Language::current().outgoing_status(call.state);

    body(metrics, cx)
        .child(pulsing_avatar(
            &call.recipient_jid,
            &call.recipient_name,
            metrics,
            cx,
        ))
        .child(identity(
            &call.recipient_name,
            status,
            call.is_video,
            metrics,
            cx,
        ))
        .child(
            div()
                .debug_selector(|| "call-cancel".into())
                .w_full()
                .flex()
                .justify_center()
                .mt(metrics.space_xs())
                .child(
                    // Cancelling a call nobody answered is not hanging up on
                    // someone, so it is an outline rather than a filled red.
                    Button::new("call-cancel")
                        .icon(ProductIcon::PhoneOff)
                        .label(crate::tr!(Cancel))
                        .danger()
                        .outline()
                        .flex_1()
                        .h(metrics.call_action_height())
                        .cursor_pointer()
                        .on_click(move |_, _window, cx| {
                            cancel_entity.update(cx, |app, cx| app.hang_up(cx));
                        }),
                ),
        )
        .child(super::devices::opener(app, entity, metrics, cx))
        .child(hint(crate::tr!(EscCancels), metrics, cx))
}

fn body(metrics: Metrics, _cx: &App) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(metrics.space_lg())
        .px(metrics.space_xxl())
        .pt(metrics.space_xxl())
        .pb(metrics.space_xl())
}

/// The avatar with a ring that breathes, which is what says "this is
/// happening now" without a word.
fn pulsing_avatar(jid: &str, name: &str, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .relative()
        .child(
            div()
                .absolute()
                .inset(-metrics.space_sm())
                .rounded_full()
                .border_1()
                .border_color(cx.theme().primary.opacity(0.35)),
        )
        .child(Avatar::new(jid.to_string(), name, metrics.avatar_call()).on(cx.theme().secondary))
}

fn identity(
    name: &str,
    status: &str,
    is_video: bool,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let icon: Icon = if is_video {
        ProductIcon::Video.into()
    } else {
        ProductIcon::Phone.into()
    };

    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(metrics.space_xs())
        .child(
            div()
                .text_size(metrics.text_heading())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(name.to_string()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(metrics.space_sm())
                .font_features(crate::components::parts::tabular())
                .text_size(metrics.text_meta())
                .text_color(cx.theme().primary)
                .child(icon.size(metrics.icon_small()))
                .child(status.to_string()),
        )
}

fn hint(text: &str, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .font_features(crate::components::parts::tabular())
        .text_size(metrics.text_micro())
        .text_color(parts::subtle(cx))
        .child(text.to_string())
}
