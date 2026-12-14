//! Confirmation surface for files waiting to be sent.
//!
//! Pasted from the clipboard or dropped onto the conversation: a preview of
//! what would go out, a caption box, and Send/Cancel. Nothing is uploaded
//! before Send is pressed.

use std::sync::Arc;

use gpui::{
    App, Entity, FocusHandle, Image, ImageSource, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, StyledImage as _, div, img,
    prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputState};
use gpui_component::{Disableable as _, FocusTrapElement as _, Sizable as _};
use velo_core::OutgoingMedia;

use crate::app::WhatsAppApp;
use crate::components::{ProductIcon, parts};
use crate::theme::Metrics;

/// One file waiting in the modal, with its preview decoded where drawable.
///
/// The selected media kind and the file's byte signature both gate previews:
/// a document stays a document, and mislabeled bytes are decoded according to
/// their actual format.
pub struct PreviewFile {
    pub file: Arc<crate::platform::picker::Picked>,
    pub image: Option<Arc<Image>>,
}

impl PreviewFile {
    /// One file waiting in the modal, decoding its preview image only where
    /// asked: the modal draws the picture for a sole file and rows for a
    /// batch, so decoding every image of a batch retains copies nothing
    /// draws.
    pub fn with_preview(file: crate::platform::picker::Picked, decode: bool) -> Self {
        let image = (decode && matches!(file.kind, OutgoingMedia::Image | OutgoingMedia::Sticker))
            .then(|| crate::platform::picker::previewable_image_mime(&file.bytes))
            .flatten()
            .and_then(gpui::ImageFormat::from_mime_type)
            .map(|format| Arc::new(Image::from_bytes(format, file.bytes.clone())));
        Self {
            file: Arc::new(file),
            image,
        }
    }

    fn kind(&self) -> OutgoingMedia {
        self.file.kind
    }
}

/// What the send-confirmation modal draws, borrowed for the frame.
///
/// One struct rather than eight arguments: the modal outgrew the argument
/// list when the file list learned to scroll.
pub struct PastePreviewProps<'a> {
    pub files: &'a [PreviewFile],
    pub photo_edit: super::photo_edit::PhotoEdit,
    pub photo_quality: super::photo_edit::PhotoQuality,
    pub caption: Option<&'a Entity<InputState>>,
    pub list_scroll: &'a gpui::ScrollHandle,
    pub app: Entity<WhatsAppApp>,
    pub can_send: bool,
    pub focus_handle: &'a FocusHandle,
    pub metrics: Metrics,
}

pub fn render_paste_preview(props: PastePreviewProps<'_>, cx: &App) -> impl IntoElement + use<> {
    let PastePreviewProps {
        files,
        photo_edit,
        photo_quality,
        caption,
        list_scroll,
        app,
        can_send,
        focus_handle,
        metrics,
    } = props;
    div()
        .id("paste-preview")
        .debug_selector(|| "paste-preview".into())
        .track_focus(focus_handle)
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .gap(metrics.space_xl())
        .p(metrics.space_xxl())
        .bg(
            parts::scrim(cx).opacity(if crate::theme::liquid_glass::active(cx) {
                0.82
            } else {
                0.92
            }),
        )
        .on_scroll(|_, _window, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Left, |_, _window, cx| {
            cx.stop_propagation();
        })
        .on_mouse_up(gpui::MouseButton::Left, |_, _window, cx| {
            cx.stop_propagation();
        })
        .on_click(|_, _window, cx| cx.stop_propagation())
        .occlude()
        .child(
            div()
                .text_size(metrics.text_title())
                .text_color(parts::on_scrim(cx))
                .child(title_for(files)),
        )
        .children(
            matches!(files, [only] if only.kind() == OutgoingMedia::Image)
                .then(|| render_photo_tools(photo_edit, app.clone(), metrics, cx)),
        )
        .when(!can_send, |el| {
            el.child(
                div()
                    .text_color(parts::on_scrim(cx))
                    .child(crate::tr!(FilesCannotBeSentRightNowNotConnected)),
            )
        })
        .child(render_files(files, list_scroll, app.clone(), metrics, cx))
        .children(caption.map(|caption| {
            div()
                .id("paste-preview-caption")
                .debug_selector(|| "paste-preview-caption".into())
                .child(Input::new(caption).w_full())
        }))
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(metrics.space_lg())
                .children(
                    files
                        .iter()
                        .any(|file| file.kind() == OutgoingMedia::Image)
                        .then(|| render_hd_toggle(photo_quality, app.clone(), metrics, cx)),
                )
                .child(
                    div()
                        .id("paste-preview-cancel")
                        .debug_selector(|| "paste-preview-cancel".into())
                        .child(
                            Button::new("paste-preview-cancel-button")
                                .label(crate::tr!(Cancel))
                                .cursor_pointer()
                                .on_click({
                                    let app = app.clone();
                                    move |_event, _window, cx| {
                                        app.update(cx, |app, cx| {
                                            app.cancel_paste_preview(cx);
                                        });
                                    }
                                }),
                        ),
                )
                .child(
                    div()
                        .id("paste-preview-send")
                        .debug_selector(|| "paste-preview-send".into())
                        .child(
                            Button::new("paste-preview-send-button")
                                .label(crate::tr!(Send))
                                .primary()
                                .disabled(!can_send)
                                .when(can_send, |button| button.cursor_pointer())
                                .on_click(move |_event, _window, cx| {
                                    app.update(cx, |app, cx| app.confirm_paste_preview(cx));
                                }),
                        ),
                ),
        )
        .focus_trap("paste-preview-trap", focus_handle)
}

/// Rotate and crop, above a sole photo.
fn render_photo_tools(
    edit: super::photo_edit::PhotoEdit,
    app: gpui::Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    use super::photo_edit::CropShape;
    use gpui_component::ActiveTheme as _;
    let on_scrim = parts::on_scrim(cx);
    let primary = cx.theme().primary;
    let rotate = app.clone();
    let chip = move |id: String, label: &'static str, selected: bool| {
        div()
            .id(gpui::SharedString::from(id))
            .px(metrics.space_lg())
            .py(metrics.space_xs())
            .rounded_full()
            .cursor_pointer()
            .text_size(metrics.text_small())
            .border_1()
            .border_color(if selected {
                primary
            } else {
                on_scrim.opacity(0.35)
            })
            .when(selected, |el| el.bg(primary.opacity(0.22)))
            .text_color(on_scrim)
            .hover(|style| style.bg(on_scrim.opacity(0.12)))
            .child(label)
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(metrics.space_md())
        .child(
            div()
                .id("photo-rotate")
                .debug_selector(|| "photo-rotate".into())
                .flex()
                .items_center()
                .gap(metrics.space_sm())
                .px(metrics.space_lg())
                .py(metrics.space_xs())
                .rounded_full()
                .cursor_pointer()
                .text_size(metrics.text_small())
                .text_color(on_scrim)
                .border_1()
                .border_color(on_scrim.opacity(0.35))
                .hover(|style| style.bg(on_scrim.opacity(0.12)))
                .child(gpui_component::Icon::new(ProductIcon::RotateCw).size(metrics.icon_media()))
                .child(crate::tr!(AttachRotate))
                .on_click(move |_, _, cx| {
                    rotate.update(cx, |app, cx| app.rotate_preview_photo(cx));
                }),
        )
        .child(
            gpui_component::Icon::new(ProductIcon::Crop)
                .size(metrics.icon_media())
                .text_color(on_scrim.opacity(0.7)),
        )
        .children(CropShape::ALL.into_iter().map(move |shape| {
            let app = app.clone();
            chip(
                format!("photo-crop-{}", shape.label()),
                shape.label(),
                edit.crop == shape,
            )
            .on_click(move |_, _, cx| {
                app.update(cx, |app, cx| app.crop_preview_photo(shape, cx));
            })
        }))
}

/// WhatsApp's HD switch: lit when photos go out at full size.
fn render_hd_toggle(
    quality: super::photo_edit::PhotoQuality,
    app: gpui::Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    use gpui_component::ActiveTheme as _;
    let hd = quality == super::photo_edit::PhotoQuality::Hd;
    let on_scrim = parts::on_scrim(cx);
    let primary = cx.theme().primary;
    div()
        .id("photo-hd")
        .debug_selector(|| "photo-hd".into())
        .flex()
        .items_center()
        .gap(metrics.space_sm())
        .px(metrics.space_lg())
        .py(metrics.space_xs())
        .rounded(metrics.radius_md())
        .cursor_pointer()
        .border_2()
        .border_color(if hd { primary } else { on_scrim.opacity(0.5) })
        .when(hd, |el| el.bg(primary.opacity(0.22)))
        .text_color(if hd { primary } else { on_scrim })
        .font_weight(gpui::FontWeight::BOLD)
        .text_size(metrics.text_small())
        .child("HD")
        .child(
            div()
                .font_weight(gpui::FontWeight::NORMAL)
                .text_color(on_scrim.opacity(0.75))
                .child(if hd {
                    crate::tr!(AttachQuality)
                } else {
                    crate::tr!(AttachStandard)
                }),
        )
        .on_click(move |_, _, cx| {
            app.update(cx, |app, cx| app.toggle_preview_hd(cx));
        })
}

/// What the modal is confirming, in one line.
fn title_for(files: &[PreviewFile]) -> String {
    if files.len() > 1 {
        return crate::tr!(send_files, files.len());
    }
    match files.first().map(PreviewFile::kind) {
        Some(OutgoingMedia::Image) => crate::tr!(SendThisImage),
        Some(OutgoingMedia::Video) => crate::tr!(SendThisVideo),
        _ => crate::tr!(SendThisFile),
    }
    .to_string()
}

/// The preview itself: the picture where there is one picture, a file list
/// otherwise.
///
/// A video has no poster frame this side can draw — the composer holds no
/// decoder — and a document has nothing to draw at all, so both are a row
/// naming what would go out rather than a blank frame pretending to show it.
fn render_files(
    files: &[PreviewFile],
    list_scroll: &gpui::ScrollHandle,
    app: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    if let [only] = files
        && let Some(image) = only.image.clone()
    {
        return div()
            .id("paste-preview-image")
            .debug_selector(|| "paste-preview-image".into())
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                img(ImageSource::Image(image))
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
            .into_any_element();
    }
    // Scrollable rather than centred: the picker bounds a selection in
    // bytes, not in rows, so a batch of small files can outgrow the modal —
    // and the modal swallows wheel events, so the list must catch them
    // first. The wheel reaches this region before the root's stop, which is
    // what keeps the caption and the controls where they are while the rows
    // move. Start alignment matters: centering overflow puts the first rows
    // above the scroll origin, where no scroll offset can reveal them. The
    // `id` wraps the region in `Stateful`, which owns the scroll builders.
    div()
        .id("paste-preview-files")
        .debug_selector(|| "paste-preview-files".into())
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(metrics.space_md())
        .overflow_y_scroll()
        .track_scroll(list_scroll)
        .children(
            files
                .iter()
                .enumerate()
                .map(|(index, file)| render_file_row(file, index, app.clone(), metrics, cx)),
        )
        .into_any_element()
}

fn render_file_row(
    file: &PreviewFile,
    index: usize,
    app: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let icon = match file.kind() {
        OutgoingMedia::Image | OutgoingMedia::Sticker => ProductIcon::Image,
        OutgoingMedia::Video | OutgoingMedia::Gif => ProductIcon::Video,
        OutgoingMedia::Document => ProductIcon::FileText,
    };
    div()
        .flex()
        .items_center()
        .gap(metrics.space_lg())
        .rounded(metrics.radius_lg())
        .bg(parts::on_scrim(cx).opacity(0.08))
        .map(|row| {
            crate::theme::liquid_glass::glass_panel(
                row,
                crate::theme::liquid_glass::Surface::Bubble,
                cx,
            )
        })
        .p(metrics.space_md())
        .child(if let Some(image) = file.image.clone() {
            img(ImageSource::Image(image))
                .size(metrics.scaled(48.))
                .object_fit(ObjectFit::Contain)
                .into_any_element()
        } else {
            gpui_component::Icon::new(icon)
                .size(metrics.icon_media())
                .text_color(parts::on_scrim(cx))
                .into_any_element()
        })
        .child(
            parts::detail_stack()
                .flex_1()
                .min_w_0()
                .child(
                    parts::one_line()
                        .text_size(metrics.text_body())
                        .text_color(parts::on_scrim(cx))
                        .child(file.file.file_name.clone()),
                )
                .child(
                    div()
                        .text_size(metrics.text_secondary())
                        .text_color(parts::on_scrim(cx).opacity(0.7))
                        .child(format!(
                            "{} · {}",
                            file.file.mime_type,
                            crate::utils::format_size(file.file.size())
                        )),
                ),
        )
        .child(
            Button::new(("remove-file", index))
                .small()
                .label(crate::tr!(Remove))
                .accessibility_label(format!("{} {}", crate::tr!(Remove), file.file.file_name))
                .tooltip(file.file.file_name.clone())
                .tab_stop(true)
                .on_click(move |_, _, cx| {
                    app.update(cx, |app, cx| app.remove_preview_file(index, cx))
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::{PreviewFile, title_for};
    use crate::platform::picker::Picked;

    fn picked(file_name: &str, mime_type: &str) -> Picked {
        let bytes = if mime_type == "image/png" {
            b"\x89PNG\r\n\x1a\nrest".to_vec()
        } else {
            vec![1, 2, 3]
        };
        Picked::automatic(file_name.to_string(), mime_type.to_string(), bytes)
    }

    #[test]
    fn title_names_what_would_go_out() {
        assert_eq!(
            title_for(&[PreviewFile::with_preview(
                picked("foto.png", "image/png"),
                true
            )]),
            "Send this image?"
        );
        assert_eq!(
            title_for(&[PreviewFile::with_preview(
                picked("clipe.mp4", "video/mp4"),
                true
            )]),
            "Send this video?"
        );
        assert_eq!(
            title_for(&[PreviewFile::with_preview(
                picked("nota.pdf", "application/pdf"),
                true
            )]),
            "Send this file?"
        );
        assert_eq!(
            title_for(&[
                PreviewFile::with_preview(picked("foto.png", "image/png"), true),
                PreviewFile::with_preview(picked("clipe.mp4", "video/mp4"), true),
            ]),
            "Send 2 files?"
        );
    }

    #[test]
    fn only_drawable_pictures_decode_a_preview() {
        assert!(
            PreviewFile::with_preview(picked("foto.png", "image/png"), true)
                .image
                .is_some()
        );
        // An SVG goes as a document, so there is nothing to draw.
        assert!(
            PreviewFile::with_preview(picked("desenho.svg", "image/svg+xml"), true)
                .image
                .is_none()
        );
        assert!(
            PreviewFile::with_preview(picked("clipe.mp4", "video/mp4"), true)
                .image
                .is_none()
        );
        let document = Picked {
            document: None,
            file_name: "foto.jpg".to_string(),
            mime_type: "image/jpeg".to_string(),
            kind: velo_core::OutgoingMedia::Document,
            bytes: b"\x89PNG\r\n\x1a\nrest".to_vec(),
        };
        assert!(PreviewFile::with_preview(document, true).image.is_none());

        let mislabeled = Picked {
            document: None,
            file_name: "foto.jpg".to_string(),
            mime_type: "image/jpeg".to_string(),
            kind: velo_core::OutgoingMedia::Image,
            bytes: b"\x89PNG\r\n\x1a\nrest".to_vec(),
        };
        assert!(PreviewFile::with_preview(mislabeled, true).image.is_some());
    }

    #[test]
    fn a_batch_holds_no_preview_copies() {
        // The modal draws rows for a batch, not pictures, so decoding there
        // retains bytes nothing draws.
        assert!(
            PreviewFile::with_preview(picked("foto.png", "image/png"), false)
                .image
                .is_none()
        );
    }
}
