//! The video and group layouts.
//!
//! The video one is what a call with a camera on either side is drawn as; the
//! group grid is still a placeholder, because the card is one object across
//! every kind of call and the shape a group call takes is a decision worth
//! making before the week the library gains it.
//!
//! A pane draws the newest frame it has and nothing else. There is no
//! "connecting" spinner over a picture and no last frame kept after a camera
//! goes off: the call state says which cameras are running, and a pane with
//! no frame for a camera that is on is a camera whose first frame has not
//! arrived — which is a second, not a state worth naming.

use gpui::{
    App, Entity, InteractiveElement as _, IntoElement, ParentElement, Styled, StyledImage as _,
    div, img,
};
use gpui_component::ActiveTheme as _;

use crate::app::WhatsAppApp;
use crate::components::Avatar;
use crate::components::parts;
use crate::theme::Metrics;
use velo_core::{ActiveCall, VideoStream};

use super::active::live_header;

/// A 1:1 video call: the peer fills the frame, we sit in the corner.
pub fn active_video(
    call: &ActiveCall,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    picture_height: gpui::Pixels,
    app: &WhatsAppApp,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_col()
        .child(live_header(
            format!("{} · {}", call.peer_name, call.elapsed_label()),
            entity.clone(),
            metrics,
            app.call_maximized(cx),
            cx,
        ))
        .child(
            div()
                .relative()
                .child(panes(call, app, metrics, picture_height, cx))
                // Over the pictures rather than between them and the dock:
                // the dock must not move under the pointer.
                .children(
                    super::dock::unheard_notice(call, entity.clone(), app, metrics, cx).map(
                        |notice| {
                            div()
                                .absolute()
                                .top(metrics.space_xl())
                                .left(metrics.space_xl())
                                .right(metrics.space_xl())
                                .rounded(metrics.radius_lg())
                                .bg(cx.theme().popover)
                                .child(notice)
                        },
                    ),
                ),
        )
        .child(video_controls(call, entity, metrics, app, cx))
}

pub(super) fn picture_height(
    available: gpui::Pixels,
    controls: gpui::Pixels,
    normal: gpui::Pixels,
    maximized: bool,
) -> gpui::Pixels {
    let remaining = (available - controls).max(gpui::px(0.0));
    if maximized {
        remaining
    } else {
        normal.min(remaining)
    }
}

/// The peer's picture with ours inset in the corner, which is how every
/// video client lays a 1:1 call out.
///
/// Shared with the phone layout rather than rebuilt there: the panes *are*
/// the call, and a second copy of them would be a second set of decisions
/// about what an absent frame says.
pub(super) fn panes(
    call: &ActiveCall,
    app: &WhatsAppApp,
    metrics: Metrics,
    height: gpui::Pixels,
    cx: &App,
) -> impl IntoElement + use<> {
    let remote = app.call_picture(VideoStream::Remote, cx).cloned();
    let local = app.call_picture(VideoStream::Local, cx).cloned();
    div()
        .relative()
        .debug_selector(|| "call-video-panes".into())
        .m(metrics.space_lg())
        .h(height)
        .rounded(metrics.radius_lg())
        .bg(cx.theme().background)
        .border_1()
        .border_color(cx.theme().border)
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .child(match remote {
            // `object_fit` is deliberately not `cover`: a call is faces, and
            // cropping one to fill a pane is how you cut somebody's head off.
            // The letterbox is the theme's deepest surface, so the picture
            // reads as the lit thing.
            Some(picture) => img(crate::video::video_image(picture))
                .size_full()
                .object_fit(gpui::ObjectFit::Contain)
                .into_any_element(),
            None => waiting_for(call, VideoStream::Remote, metrics, cx).into_any_element(),
        })
        // Our own picture sits over the peer's, small and in the corner.
        .child(
            div()
                .absolute()
                .bottom(metrics.space_md())
                .right(metrics.space_md())
                .w(metrics.avatar_call())
                .h(metrics.avatar_call() * 0.75)
                .rounded(metrics.radius_sm())
                .bg(cx.theme().secondary)
                .border_1()
                .border_color(cx.theme().border)
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(match local {
                    Some(picture) => img(crate::video::video_image(picture))
                        .size_full()
                        .object_fit(gpui::ObjectFit::Contain)
                        .into_any_element(),
                    None => waiting_for(call, VideoStream::Local, metrics, cx).into_any_element(),
                }),
        )
}

/// What a pane says when it has no frame.
///
/// Three different sentences, because they are three different situations: a
/// camera that is off is a decision somebody made, a camera that is on with
/// no frame yet is a moment, and our own camera being off during a video call
/// is the one the user can do something about.
///
/// There used to be a fourth, for a build that could draw the panes and
/// decode nothing into them: a page attaches to a daemon that may well be
/// holding a video call, so both panes were drawn with their cameras on while
/// every access unit was dropped where it arrived, and "connecting…" would
/// have been the label for the whole call. A page decodes now, so the
/// sentence has nothing left to describe.
fn waiting_for(
    call: &ActiveCall,
    stream: VideoStream,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let label = match (stream, call.video.is_on(stream)) {
        (_, true) => crate::tr!(ConnectingText),
        (VideoStream::Local, false) => crate::tr!(CameraOff),
        (VideoStream::Remote, false) => crate::tr!(NoCamera),
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(metrics.space_sm())
        .children(match stream {
            VideoStream::Remote => Some(
                Avatar::new(
                    call.peer_jid.clone(),
                    &call.peer_name,
                    metrics.avatar_inline(),
                )
                .on(cx.theme().background),
            ),
            VideoStream::Local => None,
        })
        .child(placeholder(label, metrics, cx))
}

/// A group call: a grid of participants, the speaker ringed.
///
/// Unreachable today, and kept because the grid is the decision — where the
/// controls live, how a speaker is marked, where "add" goes — and it is
/// cheaper to make now than to retrofit around a shipped audio card.
#[allow(dead_code)]
pub fn active_group(
    call: &ActiveCall,
    participants: &[(String, String)],
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    app: &WhatsAppApp,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_col()
        .child(live_header(
            format!(
                "{} · {} · {}",
                call.peer_name,
                participants.len(),
                call.elapsed_label()
            ),
            entity.clone(),
            metrics,
            app.call_maximized(cx),
            cx,
        ))
        .child(
            div()
                .m(metrics.space_lg())
                .flex()
                .flex_wrap()
                .gap(metrics.space_md())
                .children(
                    participants
                        .iter()
                        .map(|(jid, name)| participant_tile(jid, name, metrics, cx)),
                ),
        )
        .child(video_controls(call, entity, metrics, app, cx))
}

fn participant_tile(jid: &str, name: &str, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .w(metrics.call_card_width() * 0.45)
        .h(metrics.call_card_width() * 0.32)
        .rounded(metrics.radius_lg())
        .bg(cx.theme().background)
        .border_1()
        .border_color(cx.theme().border)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(metrics.space_md())
        .child(
            Avatar::new(jid.to_string(), name, metrics.avatar_inline()).on(cx.theme().background),
        )
        .child(
            div()
                .text_size(metrics.text_micro())
                .text_color(cx.theme().muted_foreground)
                .child(name.to_string()),
        )
}

fn placeholder(label: &str, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .font_features(crate::components::parts::tabular())
        .text_size(metrics.text_micro())
        .text_color(parts::faint(cx))
        .child(label.to_string())
}

/// The dock under the pictures.
fn video_controls(
    call: &ActiveCall,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    app: &WhatsAppApp,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .w_full()
        .debug_selector(|| "call-video-controls".into())
        .flex()
        .flex_shrink_0()
        .justify_center()
        .pb(metrics.space_lg())
        .child(super::dock::dock(call, entity, app, metrics, cx))
}
