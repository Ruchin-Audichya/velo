//! A call before anybody talks, and just after.

use super::*;
use crate::app::{CallOver, HowOver};
use crate::components::ProductIcon;
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_component::{Icon, IconName};
use velo_core::{IncomingCall, OutgoingCall, OutgoingCallState, WaitingCall};

/// The catalogue has these words for the middle of a line.
fn sentence(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// A ring around a face that breathes: this is happening now.
fn ringing_face(
    jid: &str,
    name: &str,
    size: f32,
    app: &WhatsAppApp,
    setting: Setting,
    ink: &Ink,
) -> Div {
    let ring = div()
        .absolute()
        .inset(-setting.u(4.))
        .rounded_full()
        .border_2()
        .border_color(ink.good);
    div()
        .relative()
        .child(crate::motion::breathe(ring, "call-ring"))
        .child(face(jid, name, setting.u(size), app))
}

/// Somebody is calling, over Velo's own window. In the corner of the screen
/// this is one of its cards, which rings there with the others.
pub(super) fn incoming(
    call: &IncomingCall,
    app: &WhatsAppApp,
    entity: &Entity<WhatsAppApp>,
    setting: Setting,
    ink: &Ink,
    cx: &App,
) -> AnyElement {
    let kind = if call.is_video {
        crate::tr!(VideoCall)
    } else {
        crate::tr!(VoiceCall)
    };
    let (line, failed) = if app.caller_not_answered(cx) {
        (crate::tr!(NotSent), true)
    } else {
        (kind, false)
    };
    let hush = |look: (Hsla, Hsla)| {
        let entity = entity.clone();
        div()
            .debug_selector(|| "call-hush".into())
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                dock::key(
                    "call-hush",
                    Icon::new(IconName::Close).size(setting.u(14.)),
                    crate::tr!(Close),
                    look,
                    setting,
                    cx,
                )
                .w(setting.u(26.))
                .h(setting.u(26.))
                .on_click(move |_, _, cx| entity.update(cx, |app, cx| app.put_call_away(cx))),
            )
            .into_any_element()
    };
    if call.is_video {
        let round = setting.u(picture::ROUND);
        return picture::frame(WIDTH, false, setting, ink)
            .child(poster(
                &call.caller_jid,
                &call.caller_name,
                setting.u(96.),
                round,
                app,
                cx,
            ))
            .children(picture::caption(&call.caller_name, line, false, setting))
            .child(rim(round))
            .child(
                div()
                    .absolute()
                    .top(setting.u(8.))
                    .right(setting.u(8.))
                    .child(hush((gpui::black().opacity(0.5), gpui::white()))),
            )
            .into_any_element();
    }
    voice::pill(
        ringing_face(&call.caller_jid, &call.caller_name, 48., app, setting, ink),
        &call.caller_name,
        voice::small(line, if failed { ink.bad } else { ink.quiet }, setting),
        Some(hush((ink.ground, ink.quiet))),
        setting,
        ink,
    )
    .pr(setting.u(12.))
    .into_any_element()
}

/// No, yes, and some words instead of either.
pub(super) fn answers(
    call: &IncomingCall,
    app: &WhatsAppApp,
    entity: &Entity<WhatsAppApp>,
    setting: Setting,
    ink: &Ink,
    cx: &App,
) -> AnyElement {
    let (no, yes) = (entity.clone(), entity.clone());
    let height = setting.u(40.);
    let field = app.caller_reply(cx).map(|input| {
        setting
            .piece(height / 2., ink)
            .debug_selector(|| "call-reply".into())
            .flex_1()
            .min_w_0()
            .h(height)
            .px(setting.u(14.))
            .flex()
            .items_center()
            .cursor_text()
            .text_size(setting.u(14.))
            .text_color(ink.strong)
            .child(
                crate::components::text_field(input)
                    .appearance(false)
                    .bordered(false)
                    .w_full()
                    .px_0()
                    .text_size(setting.u(14.)),
            )
    });
    let alone = field.is_none();
    div()
        .debug_selector(|| "call-answers".into())
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .w(setting.u(WIDTH))
        .flex()
        .items_center()
        .when(alone, |el| el.justify_center())
        .gap(setting.u(8.))
        .children(field)
        .child(
            div().debug_selector(|| "call-decline".into()).child(
                dock::end(height, height, crate::tr!(Decline), setting, ink, cx)
                    .on_click(move |_, _, cx| no.update(cx, |app, cx| app.decline_call(cx))),
            ),
        )
        .child(
            div().debug_selector(|| "call-accept".into()).child(
                yes_button(call.is_video, crate::tr!(Accept), 40., setting, ink, cx)
                    .on_click(move |_, _, cx| yes.update(cx, |app, cx| app.accept_call(cx))),
            ),
        )
        .into_any_element()
}

fn yes_button(
    video: bool,
    label: &'static str,
    size: f32,
    setting: Setting,
    ink: &Ink,
    cx: &App,
) -> Button {
    let icon = if video {
        ProductIcon::Video
    } else {
        ProductIcon::Phone
    };
    dock::round(
        "call-accept",
        icon,
        label,
        (ink.good, gpui::white()),
        setting,
        cx,
    )
    .w(setting.u(size))
    .h(setting.u(size))
}

/// We are calling: first on the way there, then ringing at their end.
pub(super) fn outgoing(
    call: &OutgoingCall,
    app: &WhatsAppApp,
    setting: Setting,
    ink: &Ink,
) -> AnyElement {
    let there = call.state != OutgoingCallState::Initiating;
    let picture = if there {
        ringing_face(
            &call.recipient_jid,
            &call.recipient_name,
            48.,
            app,
            setting,
            ink,
        )
    } else {
        div().opacity(0.55).child(face(
            &call.recipient_jid,
            &call.recipient_name,
            setting.u(48.),
            app,
        ))
    };
    let status = crate::i18n::Language::current().outgoing_status(call.state);
    voice::pill(
        picture,
        &call.recipient_name,
        voice::small(sentence(status), ink.quiet, setting),
        call.is_video.then(|| {
            Icon::new(ProductIcon::Video)
                .size(setting.u(18.))
                .text_color(ink.quiet)
                .into_any_element()
        }),
        setting,
        ink,
    )
    .debug_selector(|| "call-outgoing".into())
    .into_any_element()
}

/// Somebody else calls while this call is on.
pub(super) fn waiting(
    waiting: &WaitingCall,
    app: &WhatsAppApp,
    entity: &Entity<WhatsAppApp>,
    setting: Setting,
    ink: &Ink,
    cx: &App,
) -> AnyElement {
    let call = waiting.call();
    let (no, yes) = (entity.clone(), entity.clone());
    let button = |button: Button| button.w(setting.u(32.)).h(setting.u(32.));
    setting
        .piece(setting.u(27.), ink)
        .debug_selector(|| "call-waiting".into())
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .mt(setting.u(5.))
        .min_w(setting.u(WIDTH))
        .max_w(setting.u(WIDEST))
        .h(setting.u(54.))
        .px(setting.u(8.))
        .flex()
        .items_center()
        .gap(setting.u(8.))
        .child(div().flex_none().child(face(
            &call.caller_jid,
            &call.caller_name,
            setting.u(38.),
            app,
        )))
        .child(
            crate::components::parts::one_line()
                .flex_1()
                .min_w_0()
                .text_size(setting.u(14.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(ink.strong)
                .child(call.caller_name.clone()),
        )
        .child(
            div().debug_selector(|| "call-waiting-no".into()).child(
                button(dock::end(
                    setting.u(32.),
                    setting.u(32.),
                    crate::tr!(DeclineTheWaitingCall),
                    setting,
                    ink,
                    cx,
                ))
                .on_click(move |_, _, cx| no.update(cx, |app, cx| app.decline_waiting_call(cx))),
            ),
        )
        .child(
            div().debug_selector(|| "call-waiting-yes".into()).child(
                button(yes_button(
                    call.is_video,
                    crate::tr!(EndThisCallAndAnswer),
                    32.,
                    setting,
                    ink,
                    cx,
                ))
                .on_click(move |_, _, cx| yes.update(cx, |app, cx| app.answer_waiting_call(cx))),
            ),
        )
        .into_any_element()
}

/// What became of the call, and what may be done about it.
pub(super) fn over(
    over: &CallOver,
    app: &WhatsAppApp,
    entity: &Entity<WhatsAppApp>,
    setting: Setting,
    ink: &Ink,
    cx: &App,
) -> AnyElement {
    let (line, again) = match over.how {
        HowOver::Talked(seconds) => (
            crate::tr!(call_ended_after, velo_core::format_duration(seconds)),
            None,
        ),
        HowOver::NoAnswer => (sentence(crate::tr!(NoAnswer)), Some(crate::tr!(CallBack))),
        HowOver::Declined => (
            sentence(crate::tr!(CallDeclined)),
            Some(crate::tr!(CallBack)),
        ),
        HowOver::Failed => (
            crate::tr!(CallNotConnected).to_owned(),
            Some(crate::tr!(TryAgain)),
        ),
    };
    let colour = if over.how == HowOver::Failed {
        ink.warn
    } else {
        ink.quiet
    };
    let picture =
        div()
            .opacity(0.7)
            .child(face(&over.peer_jid, &over.peer_name, setting.u(48.), app));
    let pill = voice::pill(
        picture,
        &over.peer_name,
        voice::small(line, colour, setting),
        None,
        setting,
        ink,
    )
    .debug_selector(|| "call-over".into());
    let choices = again.map(|again| {
        let (write, retry) = (entity.clone(), entity.clone());
        let (jid, desktop) = (over.peer_jid.clone(), setting.desktop);
        div()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex()
            .gap(setting.u(8.))
            .child(
                setting
                    .piece(setting.u(19.), ink)
                    .debug_selector(|| "call-message".into())
                    .child(
                        words(
                            "call-message",
                            crate::tr!(Message),
                            (ink.ground, ink.strong),
                            setting,
                            cx,
                        )
                        .on_click(move |_, window, cx| {
                            write.update(cx, |app, cx| {
                                app.write_after_call(&jid, desktop, window, cx)
                            });
                        }),
                    ),
            )
            .child(
                div()
                    .relative()
                    .debug_selector(|| "call-again".into())
                    .children((setting.mark)([setting.u(19.); 4]))
                    .child(
                        words("call-again", again, (ink.good, gpui::white()), setting, cx)
                            .on_click(move |_, _, cx| {
                                retry.update(cx, |app, cx| app.call_again(cx))
                            }),
                    ),
            )
    });
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(setting.u(GAP))
        .child(pill)
        .children(choices)
        .into_any_element()
}

fn words(
    id: &'static str,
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
        .h(setting.u(38.))
        .p_0()
        .px(setting.u(18.))
        .rounded_full()
        .cursor_pointer()
        .accessibility_label(label)
        .child(
            div()
                .whitespace_nowrap()
                .text_size(setting.u(14.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(on)
                .child(label),
        )
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_status_begins_like_a_sentence() {
        assert_eq!(super::sentence("ringing…"), "Ringing…");
        assert_eq!(super::sentence("être"), "Être");
        assert_eq!(super::sentence(""), "");
    }
}
