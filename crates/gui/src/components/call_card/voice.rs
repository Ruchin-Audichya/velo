//! A call without pictures: a face, a name and the line under it.

use super::line::{Matter, Said};
use super::*;
use crate::components::parts;
use velo_core::ActiveCall;

/// Fixed, not random: the shape must be the same between two frames of one
/// level, or the bars shimmer on their own.
const BARS: [f32; 8] = [0.35, 0.8, 1.0, 0.5, 0.65, 0.45, 0.75, 0.4];

/// One person in a row.
pub(super) fn pill(
    face: impl IntoElement,
    name: &str,
    line: impl IntoElement,
    end: Option<AnyElement>,
    setting: Setting,
    ink: &Ink,
) -> Div {
    setting
        .piece(setting.u(32.), ink)
        .min_w(setting.u(WIDTH))
        .max_w(setting.u(WIDEST))
        .h(setting.u(64.))
        .pl(setting.u(8.))
        .pr(setting.u(16.))
        .flex()
        .items_center()
        .gap(setting.u(11.))
        .child(div().relative().flex_none().child(face))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    parts::one_line()
                        .text_size(setting.u(15.))
                        .line_height(setting.u(20.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(ink.strong)
                        .child(name.to_owned()),
                )
                .child(line),
        )
        .children(end.map(|end| div().flex_none().child(end)))
}

/// The smaller words under a name.
pub(super) fn small(text: impl Into<gpui::SharedString>, colour: Hsla, setting: Setting) -> Div {
    parts::one_line()
        // The digits must not push each other about as the seconds pass.
        .font_features(parts::tabular())
        .text_size(setting.u(13.))
        .line_height(setting.u(18.))
        .text_color(colour)
        .child(text.into())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn active(
    call: &ActiveCall,
    said: &Said,
    app: &WhatsAppApp,
    entity: &Entity<WhatsAppApp>,
    setting: Setting,
    ink: &Ink,
    cx: &App,
) -> AnyElement {
    let colour = match said.matter {
        None => ink.quiet,
        Some(Matter::AskedForVideo) => ink.good,
        Some(_) => ink.warn,
    };
    let face = div()
        .child(face(&call.peer_jid, &call.peer_name, setting.u(48.), app))
        .children(
            said.sign
                .map(|icon| line::sign(icon, ink.warn, setting, ink)),
        );
    // The bars make room for the words that say what is wrong.
    let bars = said
        .matter
        .is_none()
        .then(|| bars(call.muted, app, setting, ink, cx).into_any_element());
    pill(
        face,
        &call.peer_name,
        small(said.text.clone(), colour, setting),
        bars,
        setting,
        ink,
    )
    .debug_selector(|| "call-voice".into())
    .id("call-voice")
    .when(setting.desktop, |el| {
        let entity = entity.clone();
        el.cursor_pointer().on_click(move |_, _, cx| {
            entity.update(cx, |app, cx| app.come_back_to_call(false, cx));
        })
    })
    .map(|el| pointed(el, said, entity))
    .into_any_element()
}

/// Pointing at a line that says something is wrong tells why.
pub(super) fn pointed(
    el: gpui::Stateful<Div>,
    said: &Said,
    entity: &Entity<WhatsAppApp>,
) -> gpui::Stateful<Div> {
    let entity = entity.clone();
    el.when(said.hint.is_some(), |el| {
        el.on_hover(move |over, _, cx| {
            entity.update(cx, |app, cx| app.show_call_hint(*over, cx));
        })
    })
}

/// What our own microphone picks up.
///
/// A flat row while somebody talks is the call telling them that they are
/// not being heard, and it is the same row every time.
fn bars(muted: bool, app: &WhatsAppApp, setting: Setting, ink: &Ink, cx: &App) -> impl IntoElement {
    let level = app
        .call_audio(cx)
        .filter(|_| !muted)
        .map_or(0., |status| f32::from(status.microphone_level) / 100.);
    let colour = if muted {
        ink.quiet.opacity(0.6)
    } else {
        ink.good
    };
    let (thin, full) = (setting.u(3.), setting.u(20.));
    // The same way round in every language: it is a sound, not a sentence.
    gpui::left_to_right(
        div()
            .debug_selector(|| "call-mic-bars".into())
            .h(full)
            .flex()
            .items_center()
            .gap(thin)
            .children(BARS.map(|shape| {
                div()
                    .w(thin)
                    .h(thin + (full - thin) * (level * shape).min(1.))
                    .rounded_full()
                    .bg(colour)
            })),
    )
}
