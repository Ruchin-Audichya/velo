//! A call that is looked at: the picture is the card.
//!
//! Drawn small it is a glance, so the card follows the shape of what their
//! camera sends as far as a small card can, and fills the rest. Drawn large
//! nothing of it is cut off.

use std::sync::Arc;

use super::line::Said;
use super::*;
use crate::components::ProductIcon;
use gpui::{ObjectFit, RenderImage, StyledImage as _, img, linear_color_stop, linear_gradient};
use gpui_component::Icon;
use velo_core::{ActiveCall, VideoStream};

const HEIGHT: f32 = 236.;
const LOWEST: f32 = 160.;
const HIGHEST: f32 = 280.;
pub(super) const ROUND: f32 = 24.;

/// Width for one of height.
fn shape(picture: &RenderImage) -> f32 {
    let size = picture.size(0);
    i32::from(size.width) as f32 / i32::from(size.height).max(1) as f32
}

/// How high the small card is for the picture in it.
fn height(picture: Option<&Arc<RenderImage>>) -> f32 {
    picture.map_or(HEIGHT, |picture| {
        (WIDTH / shape(picture)).clamp(LOWEST, HIGHEST)
    })
}

/// The ground every call with a picture is drawn on, in its size.
pub(super) fn frame(tall: f32, large: bool, setting: Setting, ink: &Ink) -> Div {
    setting
        .piece(setting.u(ROUND), ink)
        .debug_selector(|| "call-picture".into())
        .bg(gpui::black())
        .map(|el| {
            if large {
                el.w_full().flex_1().min_h_0()
            } else {
                el.w(setting.u(WIDTH)).h(setting.u(tall))
            }
        })
}

/// The name and the line under it, white over the foot of any picture.
pub(super) fn caption(name: &str, line: &str, large: bool, setting: Setting) -> [Div; 2] {
    let (big, small) = if large { (20., 15.) } else { (14., 12.5) };
    let dark = linear_color_stop(gpui::black().opacity(0.7), 0.);
    let clear = linear_color_stop(gpui::black().opacity(0.), 1.);
    [
        div()
            .absolute()
            .left_0()
            .bottom_0()
            .w_full()
            .h(setting.u(if large { 130. } else { 96. }))
            .rounded_b(setting.u(ROUND))
            .bg(linear_gradient(0., dark, clear)),
        div()
            .absolute()
            .left(setting.u(if large { 22. } else { 13. }))
            .bottom(setting.u(if large { 18. } else { 10. }))
            // Clear of our own picture, in the other corner.
            .right(setting.u(if large { 230. } else { 74. }))
            .text_color(gpui::white())
            .child(
                crate::components::parts::one_line()
                    .text_size(setting.u(big))
                    .line_height(setting.u(big * 1.3))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(name.to_owned()),
            )
            .child(
                voice::small(line.to_owned(), gpui::white().opacity(0.92), setting)
                    .text_size(setting.u(small))
                    .line_height(setting.u(small * 1.35)),
            ),
    ]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn active(
    call: &ActiveCall,
    said: &Said,
    app: &WhatsAppApp,
    entity: &Entity<WhatsAppApp>,
    setting: Setting,
    ink: &Ink,
    large: bool,
    cx: &App,
) -> AnyElement {
    let round = setting.u(ROUND);
    let remote = app.call_picture(VideoStream::Remote, cx).cloned();
    let local = app.call_picture(VideoStream::Local, cx).cloned();
    // Only two pictures can change places: a swap that left a sentence in the
    // middle and a face in the corner would be a worse view of the same call.
    let swapped = app.call_card(cx).swapped && remote.is_some() && local.is_some();
    let (main, own) = if swapped {
        (local, remote)
    } else {
        (remote, local)
    };
    let still = said.matter == Some(line::Matter::VideoStopped);
    let camera_off = !call.video.is_on(VideoStream::Remote);
    let tall = height(main.as_ref());
    // A camera that is on without a picture yet is a second worth holding the
    // place for. One that is off has nothing to show, and the button says so.
    let expected = own.is_some() || call.video.is_on(VideoStream::Local);

    let ground = match main {
        Some(picture) => img(crate::video::video_image(picture))
            .size_full()
            .rounded(round)
            // Small it is a glance, and a face with bars beside it is a
            // smaller face. Large it is watched, and nothing may be missing.
            .object_fit(if large {
                ObjectFit::Contain
            } else {
                ObjectFit::Cover
            })
            .when(still, |el| el.opacity(0.45))
            .into_any_element(),
        None => nobody(call, app, setting, large, cx).into_any_element(),
    };
    let time = if said.is_trouble() {
        // The words are on the picture's upper edge, in their own colour.
        call.elapsed_label()
    } else {
        said.text.clone()
    };
    let larger = entity.clone();
    let press = entity.clone();
    let desktop = setting.desktop;
    frame(tall, large, setting, ink)
        .id("call-video")
        .debug_selector(|| "call-video-panes".into())
        .on_click(move |event, _, cx| {
            if desktop {
                larger.update(cx, |app, cx| app.come_back_to_call(false, cx));
            } else if event.click_count() == 2 {
                larger.update(cx, |app, cx| app.enlarge_call(desktop, cx));
            }
        })
        .child(ground)
        .children(caption(&call.peer_name, &time, large, setting))
        .child(rim(round))
        .when(camera_off, |el| {
            el.child(
                div()
                    .absolute()
                    .left(setting.u(13.))
                    .top(setting.u(13.))
                    .text_color(gpui::white().opacity(0.9))
                    .child(Icon::new(ProductIcon::VideoOff).size(setting.u(16.))),
            )
        })
        .when(said.is_trouble(), |el| {
            el.child(notice(said, entity, setting, ink))
        })
        .when(expected, |el| {
            el.child(corner(own, entity, setting, large, app, cx))
        })
        .child(
            div()
                .debug_selector(|| "call-maximize".into())
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .absolute()
                .top(setting.u(8.))
                .right(setting.u(8.))
                .child(
                    dock::round(
                        "call-maximize",
                        if large {
                            ProductIcon::Minimize
                        } else {
                            ProductIcon::Maximize
                        },
                        if large {
                            crate::tr!(RestoreCallView)
                        } else {
                            crate::tr!(MaximizeCallView)
                        },
                        (gpui::black().opacity(0.5), gpui::white()),
                        setting,
                        cx,
                    )
                    .w(setting.u(28.))
                    .h(setting.u(28.))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        press.update(cx, |app, cx| app.enlarge_call(desktop, cx));
                    }),
                ),
        )
        .into_any_element()
}

/// What is wrong, where no face is.
fn notice(
    said: &Said,
    entity: &Entity<WhatsAppApp>,
    setting: Setting,
    ink: &Ink,
) -> impl IntoElement + use<> {
    div()
        .id("call-notice")
        .debug_selector(|| "call-notice".into())
        .absolute()
        .left(setting.u(9.))
        .top(setting.u(9.))
        .flex()
        .items_center()
        .gap(setting.u(6.))
        // Clear of the button in the other corner.
        .max_w(setting.u(WIDTH - 9. - 28. - 14.))
        .h(setting.u(26.))
        .pl(setting.u(8.))
        .pr(setting.u(11.))
        .rounded_full()
        .bg(ink.warn)
        .text_size(setting.u(12.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(gpui::black().opacity(0.85))
        .children(
            said.sign
                .map(|icon| Icon::new(icon).size(setting.u(13.)).flex_none()),
        )
        .child(crate::components::parts::one_line().child(said.text.clone()))
        .map(|el| voice::pointed(el, said, entity))
}

/// Who it is with, while there is no picture of them.
fn nobody(call: &ActiveCall, app: &WhatsAppApp, setting: Setting, large: bool, cx: &App) -> Div {
    let round = setting.u(ROUND);
    let hue = cx.product().speaker(&call.peer_jid);
    div()
        .absolute()
        .inset_0()
        .rounded(round)
        .bg(gpui::black().blend(hue.opacity(0.26)))
        .flex()
        .items_center()
        .justify_center()
        .pb(setting.u(26.))
        .child(face(
            &call.peer_jid,
            &call.peer_name,
            setting.u(if large { 148. } else { 84. }),
            app,
        ))
}

/// The small picture over the corner of the large one. Pressing it swaps
/// the two.
fn corner(
    picture: Option<Arc<RenderImage>>,
    entity: &Entity<WhatsAppApp>,
    setting: Setting,
    large: bool,
    app: &WhatsAppApp,
    cx: &App,
) -> impl IntoElement + use<> {
    // As wide as the picture itself: no bars beside it, and nothing cut off.
    let shape = picture
        .as_ref()
        .map_or(0.78, |picture| shape(picture).clamp(0.5, 1.8));
    let (width, height) = if large {
        // A share of the room, so it stays a face in a large window.
        let room = f32::from(app.call_card(cx).room().height) * 0.24;
        let height = px(room).clamp(setting.u(110.), setting.u(200.));
        (height * shape, height)
    } else {
        let height = if shape < 1. {
            72.
        } else {
            56. / shape.min(1.35)
        };
        (setting.u((height * shape).min(76.)), setting.u(height))
    };
    let round = setting.u(if large { 18. } else { 12. });
    let ready = picture.is_some();
    let entity = entity.clone();
    let tip = !setting.desktop;
    div()
        .id("call-picture-corner")
        .debug_selector(|| "call-picture-corner".into())
        .absolute()
        .bottom(setting.u(if large { 14. } else { 8. }))
        .right(setting.u(if large { 14. } else { 8. }))
        .w(width)
        .h(height)
        .rounded(round)
        .bg(gpui::black().blend(gpui::white().opacity(0.12)))
        .shadow_md()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(picture.map(|picture| {
            img(crate::video::video_image(picture))
                .size_full()
                .rounded(round)
                .object_fit(ObjectFit::Cover)
        }))
        .child(rim(round))
        .when(ready, |el| {
            el.cursor_pointer()
                .when(tip, |el| {
                    el.tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new(crate::tr!(SwapCallPictures))
                            .build(window, cx)
                    })
                })
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    entity.update(cx, |app, cx| app.swap_call_pictures(cx));
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_small_card_follows_the_picture_within_reason() {
        let of = |width, height| {
            Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(
                image::Frame::new(image::RgbaImage::new(width, height)),
                1,
            )))
        };
        assert_eq!(height(None), HEIGHT);
        // A phone held upright, and a computer.
        assert_eq!(height(Some(&of(72, 128))), HIGHEST);
        assert_eq!(height(Some(&of(128, 72))), LOWEST);
        assert_eq!(height(Some(&of(100, 100))), WIDTH);
    }
}
