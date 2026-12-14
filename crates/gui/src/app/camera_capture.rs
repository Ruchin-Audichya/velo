//! Taking a photo with the camera: a live view, a shutter, and the picture
//! handed to the ordinary send preview, where it can be captioned, edited
//! or sent in HD like any other photo.
//!
//! The view is the camera preview Settings already opens, so the device,
//! its mode and its permission prompt are the ones a call uses.

use super::*;
use crate::theme::Metrics;
use gpui_component::ActiveTheme as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::button::Button;

/// The chat a photo being taken is for.
pub(super) struct CameraCapture {
    jid: String,
    /// Repaints this view as each preview frame lands. Dropped with it.
    _frames: gpui::Subscription,
}

impl WhatsAppApp {
    /// Open the camera for the chat on screen.
    pub(super) fn open_camera_capture(&mut self, cx: &mut Context<Self>) {
        let Some(jid) = self.selected_chat.clone() else {
            return;
        };
        if self.call_state(cx).is_busy() {
            self.notify_user(
                "End the call first: the camera is in use.",
                notices::Tone::Problem,
                cx,
            );
            return;
        }
        let frames = cx.observe(&self.settings, |app, _, cx| {
            if app.camera_capture.is_some() {
                cx.notify();
            }
        });
        self.camera_capture = Some(CameraCapture {
            jid,
            _frames: frames,
        });
        self.start_camera_preview(cx);
        cx.notify();
    }

    /// Close the camera without taking anything. For Escape and Cancel.
    pub(super) fn close_camera_capture(&mut self, cx: &mut Context<Self>) -> bool {
        if self.camera_capture.take().is_some() {
            self.cancel_camera_preview(cx);
            cx.notify();
            true
        } else {
            false
        }
    }

    /// Keep the frame on screen, close the camera, and offer the photo.
    fn take_photo(&mut self, cx: &mut Context<Self>) {
        let Some(frame) = self.camera_preview_image(cx) else {
            return;
        };
        let Some(capture) = self.camera_capture.take() else {
            return;
        };
        self.cancel_camera_preview(cx);
        match photo_from_frame(&frame) {
            Ok(bytes) => {
                let picked = crate::platform::picker::Picked {
                    document: None,
                    file_name: format!(
                        "Velo photo {}.jpg",
                        wacore::time::now_utc()
                            .with_timezone(&chrono::Local)
                            .format("%Y-%m-%d at %H.%M.%S")
                    ),
                    mime_type: "image/jpeg".to_string(),
                    kind: velo_core::OutgoingMedia::Image,
                    bytes,
                };
                self.open_confirmation(
                    capture.jid,
                    None,
                    crate::platform::picker::Chosen {
                        files: vec![picked],
                        refused: Vec::new(),
                    },
                    cx,
                );
            }
            Err(error) => self.notify_user(
                format!("The photo couldn't be taken: {error}"),
                notices::Tone::Problem,
                cx,
            ),
        }
        cx.notify();
    }
}

/// A preview frame (BGRA, as GPUI keeps it) as a JPEG.
fn photo_from_frame(frame: &gpui::RenderImage) -> Result<Vec<u8>, String> {
    let size = frame.size(0);
    let (width, height) = (size.width.0 as u32, size.height.0 as u32);
    let bytes = frame.as_bytes(0).ok_or("the camera gave no picture")?;
    if width == 0 || height == 0 || bytes.len() < (width * height * 4) as usize {
        return Err("the camera gave an empty picture".into());
    }
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for pixel in bytes.as_chunks::<4>().0 {
        rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92)
        .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(|error| error.to_string())?;
    Ok(out.into_inner())
}

pub(super) fn render_camera_capture(
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics: Metrics = cx.product().metrics;
    let frame = app.camera_preview_image(cx);
    let status = app.call_device_status(cx);
    let cancel = entity.clone();
    let shutter = entity;
    let ready = frame.is_some();
    let view = match frame {
        Some(frame) => gpui::img(gpui::ImageSource::Render(frame))
            .size_full()
            .object_fit(gpui::ObjectFit::Contain)
            .into_any_element(),
        None => div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(crate::components::parts::on_scrim(cx).opacity(0.8))
            .child(if status.is_empty() {
                "Opening the camera…".to_string()
            } else {
                status
            })
            .into_any_element(),
    };
    let ring = metrics.scaled(64.);
    div()
        .id("camera-capture-modal")
        .debug_selector(|| "camera-capture".into())
        .track_focus(focus)
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .gap(metrics.space_xl())
        .p(metrics.space_xxl())
        .bg(crate::components::parts::scrim(cx).opacity(0.96))
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .text_size(metrics.text_title())
                .text_color(crate::components::parts::on_scrim(cx))
                .child("Take a photo"),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .rounded(metrics.radius_xl())
                .overflow_hidden()
                .child(crate::motion::fade_in(
                    div().size_full().child(view),
                    "camera-view",
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(metrics.space_xxl())
                .child(
                    Button::new("camera-cancel")
                        .label(crate::tr!(Cancel))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cancel.update(cx, |app, cx| {
                                app.close_camera_capture(cx);
                            });
                        }),
                )
                .child(
                    div()
                        .id("camera-shutter")
                        .debug_selector(|| "camera-shutter".into())
                        .size(ring)
                        .rounded_full()
                        .border_4()
                        .border_color(crate::components::parts::on_scrim(cx))
                        .p(metrics.space_xs())
                        .when(ready, |el| el.cursor_pointer())
                        .opacity(if ready { 1.0 } else { 0.4 })
                        .child(
                            div()
                                .size_full()
                                .rounded_full()
                                .bg(cx.theme().primary)
                                .hover(|style| style.opacity(0.85)),
                        )
                        .on_click(move |_, _, cx| {
                            if ready {
                                shutter.update(cx, |app, cx| app.take_photo(cx));
                            }
                        }),
                ),
        )
        .focus_trap("camera-capture-trap", focus)
}
