//! A picture at the size of the window.
//!
//! Covers the app rather than floating over it: looking at a photo is a mode,
//! not a panel, and a scrim that leaves the conversation half-readable
//! underneath invites clicking through to it by accident.

mod zoom;
use crate::retained_image::RetainedImage;
use std::sync::Arc;

use gpui::StyledImage as _;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, RenderImage, SharedString,
    StatefulInteractiveElement, Styled, div, img, prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::spinner::Spinner;
use gpui_component::{Disableable as _, FocusTrapElement as _, Icon, IconName, Sizable as _};

use crate::app::{MediaViewer, VIEWER_CONTEXT, ViewerNext, ViewerPrev, WhatsAppApp};
use crate::components::ProductIcon;
use crate::components::parts;
use crate::theme::Metrics;
use crate::utils::format_list_time;

/// How much of a caption the viewer shows before it scrolls, in multiples of
/// its own type size.
///
/// A caption is the sender's text and has no length limit, so this is what
/// keeps the picture from being pushed off its own screen. Roughly six lines
/// at the usual line height, which is most captions whole.
pub(crate) const CAPTION_LINES: f32 = 9.0;
use velo_core::{ChatMessage, MediaType};

/// What the viewer needs that only the app can resolve.
pub struct ViewerProps {
    pub immersive: bool,
    pub thumbnails: Vec<(String, Option<gpui::ImageSource>)>,
    pub message: ChatMessage,
    /// The decoded image, when the app's cache has one. Video shows its
    /// current frame instead.
    pub image: Option<RetainedImage>,
    /// The message's thumbnail, shown large while the full picture is still
    /// on its way — a preview before anything is saved.
    pub preview: Option<RetainedImage>,
    pub frame: Option<Arc<RenderImage>>,
    pub is_loading: bool,
    pub author: SharedString,
}

pub(super) fn caption_text(message: &ChatMessage) -> Option<&str> {
    if crate::labs::hidden_by_delete(message) {
        return None;
    }
    message
        .media
        .as_ref()?
        .caption
        .as_deref()
        .filter(|v| !v.is_empty())
        .or_else(|| (!message.content.is_empty()).then_some(message.content.as_str()))
}

fn image_format(message: &ChatMessage) -> Option<gpui::ImageFormat> {
    let media = message.media.as_ref()?;
    if crate::labs::hidden_by_delete(message)
        || media.media_type != MediaType::Image
        || media.data_is_preview
        || media.data.is_empty()
    {
        return None;
    }
    crate::utils::mime_to_image_format(&media.mime_type)
}

enum Operation {
    Copy,
    Download,
    SaveAs,
}

fn perform(entity: &Entity<WhatsAppApp>, op: Operation, cx: &mut App) {
    entity.update(cx, |app, cx| {
        let Some(message) = app
            .media_viewer_message(cx)
            .filter(|m| !crate::labs::hidden_by_delete(m))
        else {
            return;
        };
        let Some(media) = message
            .media
            .as_ref()
            .filter(|m| !m.data_is_preview && !m.data.is_empty())
        else {
            return;
        };
        let id = message.id.clone();
        match op {
            Operation::Copy => {
                if let Some(format) = image_format(message) {
                    cx.write_to_clipboard(gpui::ClipboardItem {
                        entries: vec![gpui::ClipboardEntry::Image(gpui::Image {
                            format,
                            bytes: (*media.data).clone(),
                            id: 0,
                        })],
                    });
                }
            }
            Operation::Download => app.download_media(&id, cx),
            Operation::SaveAs => app.save_media_as(&id, cx),
        }
    });
}

fn fullscreen(entity: &Entity<WhatsAppApp>, window: &mut gpui::Window, cx: &mut App) {
    entity.update(cx, |app, cx| {
        if let Some(entered) = app.viewer_focus_mode.take() {
            if entered && window.is_fullscreen() {
                window.toggle_fullscreen();
            }
        } else {
            let enter = !window.is_fullscreen();
            app.viewer_focus_mode = Some(enter);
            if enter {
                window.toggle_fullscreen();
            }
        }
        cx.notify();
    });
}

pub fn render_media_viewer(
    viewer: &MediaViewer,
    props: ViewerProps,
    entity: Entity<WhatsAppApp>,
    focus_handle: &gpui::FocusHandle,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let scrim_entity = entity.clone();
    let key_prev_entity = entity.clone();
    let key_next_entity = entity.clone();
    let prev_entity = entity.clone();
    let next_entity = entity.clone();
    let close_entity = entity.clone();
    let key_copy = entity.clone();
    let key_download = entity.clone();
    let key_saveas = entity.clone();
    let retry = entity.clone();
    let can_retry = !props.is_loading
        && props.image.is_none()
        && props.message.media.as_ref().is_some_and(|m| {
            m.media_type == MediaType::Image
                && m.cache_key.is_none()
                && m.downloadable.is_some()
                && (m.data_is_preview || m.data.is_empty())
        });
    let restore = entity.clone();
    let key_full = entity.clone();
    let navigate = entity.clone();
    let immersive = props.immersive;
    let save_entity = entity;
    let message_id = props.message.id.clone();
    let fade_key = message_id.clone();
    let can_step = viewer.can_step();
    let position: Option<SharedString> = viewer.position().map(Into::into);
    let is_video = props
        .message
        .media
        .as_ref()
        .is_some_and(|media| media.media_type == MediaType::Video);
    let caption: Option<SharedString> = caption_text(&props.message).map(|v| v.to_owned().into());
    let when: SharedString = format_list_time(&props.message.timestamp).into();

    div()
        .id("media-viewer")
        .key_context(VIEWER_CONTEXT)
        .track_focus(focus_handle)
        // The viewer is modal, so it has to actually *be* a lid. It covers
        // the window, but covering is only paint: a wheel event over the
        // scrim still reached the timeline underneath and scrolled the
        // conversation nobody could see. Swallowing it here is what makes the
        // picture the only thing on screen that responds.
        .on_scroll(|_, _window, cx| cx.stop_propagation())
        // Mouse-up is where GPUI synthesizes click handlers. Stop both halves
        // of the pointer sequence at the modal, after a child control has had
        // its own chance to act, and occlude overlapping hitboxes behind it.
        .on_mouse_down(gpui::MouseButton::Left, |_, _window, cx| {
            cx.stop_propagation();
        })
        .on_mouse_up(gpui::MouseButton::Left, |_, _window, cx| {
            cx.stop_propagation();
        })
        .on_click(|_, _window, cx| cx.stop_propagation())
        .occlude()
        .on_action(move |_: &crate::app::ViewerFullscreen, window, cx| {
            fullscreen(&key_full, window, cx)
        })
        .on_action(move |_: &ViewerPrev, _window, cx| {
            key_prev_entity.update(cx, |app, cx| app.step_media_viewer(false, cx));
        })
        .on_action(move |_: &ViewerNext, _window, cx| {
            key_next_entity.update(cx, |app, cx| app.step_media_viewer(true, cx));
        })
        .on_action(move |_: &crate::app::ViewerCopy, _, cx| {
            cx.stop_propagation();
            perform(&key_copy, Operation::Copy, cx);
        })
        .on_action(move |_: &crate::app::ViewerDownload, _, cx| {
            cx.stop_propagation();
            perform(&key_download, Operation::Download, cx);
        })
        .on_action(move |_: &crate::app::ViewerSaveAs, _, cx| {
            cx.stop_propagation();
            perform(&key_saveas, Operation::SaveAs, cx);
        })
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        // Nearly opaque rather than a light wash: the point is that nothing
        // else is competing with the picture.
        .bg(parts::scrim(cx).opacity(0.98))
        .when(!immersive, |view| {
            view.child(render_bar(
                props.author,
                when,
                position,
                // The bytes, not the picture. `save_media` writes `media.data`
                // and never asks the decoder anything, so gating on a decoded
                // image refused to save exactly the file worth saving elsewhere:
                // one this build cannot display but another program can.
                props
                    .message
                    .media
                    .as_ref()
                    .is_some_and(|media| !media.data.is_empty() && !media.data_is_preview),
                close_entity,
                save_entity,
                image_format(&props.message).is_some(),
                metrics,
                cx,
            ))
        })
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(metrics.space_lg())
                .when(!immersive, |el| {
                    el.px(metrics.space_xl()).child(step_button(
                        "viewer-prev",
                        IconName::ChevronLeft,
                        crate::tr!(Previous),
                        can_step,
                        parts::on_scrim(cx),
                        move |cx| {
                            prev_entity.update(cx, |app, cx| app.step_media_viewer(false, cx));
                        },
                    ))
                })
                .child(
                    // Clicking the empty space around the picture closes the
                    // viewer, the way every picture viewer behaves; clicking
                    // the picture itself does not, so a mis-aimed drag on it
                    // is not a dismissal.
                    div()
                        .id("viewer-scrim")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(move |_, _window, cx| {
                            scrim_entity.update(cx, |app, cx| {
                                app.close_media_viewer(cx);
                            });
                        })
                        .child(
                            // The picture swallows its own clicks. Without
                            // this they bubble to the scrim and dismiss the
                            // viewer, so a mis-aimed drag on the photo closes
                            // the thing being looked at.
                            div()
                                .id(SharedString::from(format!("viewer-frame-{fade_key}")))
                                .flex()
                                .max_w_full()
                                .max_h_full()
                                .on_click(|_, _window, cx| cx.stop_propagation())
                                // Faded in per picture, so stepping to the
                                // next one settles rather than snaps.
                                .child(crate::motion::fade_in(
                                    div().flex().size_full().child(render_frame(
                                        props.image.map(|image| (image, immersive)),
                                        props.preview,
                                        props.frame,
                                        is_video,
                                        props.is_loading,
                                        metrics,
                                        cx,
                                    )),
                                    gpui::ElementId::Name(format!("viewer-in-{fade_key}").into()),
                                )),
                        ),
                )
                .when(!immersive, |el| {
                    el.child(step_button(
                        "viewer-next",
                        IconName::ChevronRight,
                        crate::tr!(Next),
                        can_step,
                        parts::on_scrim(cx),
                        move |cx| {
                            next_entity.update(cx, |app, cx| app.step_media_viewer(true, cx));
                        },
                    ))
                }),
        )
        .when(immersive, |el| {
            el.child(
                div()
                    .absolute()
                    .top(metrics.space_md())
                    .right(metrics.space_md())
                    .child(
                        Button::new("viewer-restore")
                            .label("Show controls · F")
                            .rounded_full()
                            .on_click(move |_, window, cx| fullscreen(&restore, window, cx)),
                    ),
            )
        })
        .when(!props.thumbnails.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .gap(metrics.space_sm())
                    .py(metrics.space_sm())
                    .children(
                        props
                            .thumbnails
                            .into_iter()
                            .enumerate()
                            .map(|(i, (id, source))| {
                                let active = id == message_id;
                                let navigate = navigate.clone();
                                div()
                                    .id(("viewer-thumb", i))
                                    .size(metrics.avatar_row())
                                    .rounded(metrics.radius_md())
                                    .overflow_hidden()
                                    .cursor_pointer()
                                    .bg(parts::on_scrim(cx).opacity(0.14))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(active, |tile| {
                                        tile.border_2().border_color(parts::on_scrim(cx))
                                    })
                                    .when(!active, |tile| {
                                        tile.opacity(0.65).hover(|tile| tile.opacity(1.))
                                    })
                                    .child(match source {
                                        Some(source) => img(source)
                                            .size_full()
                                            .object_fit(gpui::ObjectFit::Cover)
                                            .into_any_element(),
                                        None => Icon::new(ProductIcon::Image)
                                            .text_color(parts::on_scrim(cx))
                                            .into_any_element(),
                                    })
                                    .on_click(move |_, window, cx| {
                                        navigate.update(cx, |app, cx| {
                                            app.open_media_viewer(&id, window, cx)
                                        })
                                    })
                            }),
                    ),
            )
        })
        .when(can_retry, |viewer| {
            viewer.child(
                div().flex().justify_center().py(metrics.space_sm()).child(
                    Button::new("viewer-retry")
                        .primary()
                        .rounded_full()
                        .label(crate::tr!(RetryNow))
                        .icon(IconName::Redo)
                        .on_click(move |_, _, cx| {
                            retry.update(cx, |app, cx| app.fetch_viewer_picture(cx))
                        }),
                ),
            )
        })
        .children(caption.filter(|_| !immersive).map(|caption| {
            // Bounded, and scrolled past that. A caption is the sender's text
            // with no length limit, and a band that refuses to shrink pushes
            // the picture's own `flex_1 min_h_0` pane to zero: the photo
            // vanishes, the caption fills the screen, and what does not fit
            // is cut off the bottom with no way to reach it.
            div()
                .id("viewer-caption")
                .flex_shrink_0()
                .max_h(metrics.text_secondary() * CAPTION_LINES)
                .overflow_y_scroll()
                .px(metrics.space_xxxl())
                .py(metrics.space_xl())
                .flex()
                .justify_center()
                .child(
                    div()
                        .max_w(metrics.reading_width())
                        .text_size(metrics.text_secondary())
                        .text_color(parts::on_scrim(cx))
                        .child(caption.clone()),
                )
                .child(
                    Button::new("viewer-caption-copy")
                        .rounded_full()
                        .ghost()
                        .icon(Icon::new(IconName::Copy).text_color(parts::on_scrim(cx)))
                        .tooltip(crate::tr!(CopyCaption))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                caption.to_string(),
                            ))
                        }),
                )
        }))
        // And the same for the keyboard: Tab inside a modal cycles its own
        // controls rather than walking into the chat list behind it.
        .focus_trap("media-viewer-trap", focus_handle)
}

/// Who sent it, when, and the two things to do with it.
#[allow(clippy::too_many_arguments)]
fn render_bar(
    author: SharedString,
    when: SharedString,
    position: Option<SharedString>,
    // Whether the viewer decoded anything, which is whether there is a file
    // to save.
    can_save: bool,
    close_entity: Entity<WhatsAppApp>,
    save_entity: Entity<WhatsAppApp>,
    can_copy: bool,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    // The theme's own inks are the wrong answer here: `background` is the
    // *deepest* surface in a dark preset, which is near-black text on a
    // near-black scrim, and in the light preset it is white on white. The
    // viewer's ground is its own pair of tokens for exactly that reason.
    let on_scrim = parts::on_scrim(cx);

    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(metrics.space_sm())
        .px(metrics.space_lg())
        .py(metrics.space_lg())
        .child(
            parts::detail_stack()
                .child(
                    parts::one_line()
                        .text_size(metrics.text_secondary())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(on_scrim)
                        .child(author),
                )
                .child(
                    div()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .font_features(crate::components::parts::tabular())
                        .text_size(metrics.text_meta())
                        .text_color(on_scrim.opacity(0.7))
                        .child(when),
                ),
        )
        .children(position.map(|position| {
            div()
                .flex_shrink_0()
                .font_weight(gpui::FontWeight::MEDIUM)
                .font_features(crate::components::parts::tabular())
                .text_size(metrics.text_meta())
                .text_color(on_scrim.opacity(0.7))
                .child(position)
        }))
        .child({
            let entity = save_entity.clone();
            Button::new("viewer-fullscreen")
                .label("Full screen")
                .rounded_full()
                .tooltip("Hide controls · F")
                .on_click(move |_, window, cx| fullscreen(&entity, window, cx))
        })
        .when(can_copy, |bar| {
            let entity = save_entity.clone();
            bar.child(
                Button::new("viewer-copy")
                    .rounded_full()
                    .ghost()
                    .icon(Icon::new(IconName::Copy).text_color(on_scrim))
                    .tooltip(crate::tr!(CopyImage))
                    .on_click(move |_, _, cx| perform(&entity, Operation::Copy, cx)),
            )
        })
        .child({
            let entity = save_entity.clone();
            Button::new("viewer-download")
                .rounded_full()
                .ghost()
                .icon(Icon::new(ProductIcon::Download).text_color(on_scrim))
                .disabled(!can_save)
                .tooltip(crate::tr!(DownloadToFolder))
                .on_click(move |_, _, cx| perform(&entity, Operation::Download, cx))
        })
        .child(
            Button::new("viewer-save")
                .rounded_full()
                .ghost()
                .icon(Icon::new(IconName::FolderOpen).text_color(on_scrim))
                .disabled(!can_save)
                .tooltip(crate::tr!(SaveAs))
                .on_click(move |_, _, cx| perform(&save_entity, Operation::SaveAs, cx)),
        )
        .child(
            Button::new("viewer-close")
                .rounded_full()
                .icon(Icon::new(IconName::Close).text_color(on_scrim))
                .ghost()
                .tooltip(crate::tr!(Close))
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    close_entity.update(cx, |app, cx| {
                        app.close_media_viewer(cx);
                    });
                }),
        )
}

/// The picture itself, contained so nothing is cropped.
fn render_frame(
    image: Option<(RetainedImage, bool)>,
    preview: Option<RetainedImage>,
    frame: Option<Arc<RenderImage>>,
    is_video: bool,
    is_loading: bool,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    // The decoded frame first. A video's own bytes decode to its poster
    // image, so asking the still first would draw a frozen picture over a
    // player that is running — the same ordering mistake the status reader
    // made. The viewer only opens pictures today, which is what keeps this
    // from being visible rather than what makes it right.
    if let Some(frame) = frame {
        return img(crate::video::video_image(frame))
            .max_w_full()
            .max_h_full()
            .object_fit(gpui::ObjectFit::Contain)
            .rounded(metrics.radius_md())
            .into_any_element();
    }
    if let Some(image) = image {
        return zoom::Photo(image.0, image.1).into_any_element();
    }
    // The thumbnail, stretched to the viewer while the real picture is on
    // its way. Soft, but it is the photo, and it is there at once.
    if let Some(preview) = preview {
        return div()
            .id("viewer-preview")
            .debug_selector(|| "viewer-preview".into())
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                img(preview.preview_source(true))
                    .size_full()
                    .object_fit(gpui::ObjectFit::Contain)
                    .rounded(metrics.radius_md())
                    .opacity(0.85),
            )
            .when(is_loading, |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom(metrics.space_xl())
                        .flex()
                        .items_center()
                        .gap(metrics.space_md())
                        .px(metrics.space_lg())
                        .py(metrics.space_sm())
                        .rounded_full()
                        .bg(parts::scrim(cx).opacity(0.7))
                        .child(
                            Spinner::new()
                                .small()
                                .color(parts::on_scrim(cx).opacity(0.8)),
                        )
                        .child(
                            div()
                                .text_size(metrics.text_small())
                                .text_color(parts::on_scrim(cx).opacity(0.85))
                                .child(crate::tr!(LoadingFullQuality)),
                        ),
                )
            })
            .into_any_element();
    }

    if is_loading {
        return div()
            .id("viewer-loading")
            .debug_selector(|| "viewer-loading".into())
            .flex()
            .flex_col()
            .items_center()
            .gap(metrics.space_lg())
            .child(
                Spinner::new()
                    .small()
                    .color(parts::on_scrim(cx).opacity(0.6)),
            )
            .child(
                div()
                    .text_size(metrics.text_secondary())
                    .text_color(parts::on_scrim(cx).opacity(0.6))
                    .child(crate::tr!(LoadingImage)),
            )
            .into_any_element();
    }

    // Bytes the viewer cannot decode. Saying so beats an empty black screen
    // that reads as a hung window.
    div()
        .id("viewer-unavailable")
        .debug_selector(|| "viewer-unavailable".into())
        .flex()
        .flex_col()
        .items_center()
        .gap(metrics.space_lg())
        .child(
            Icon::new(if is_video {
                ProductIcon::Film
            } else {
                ProductIcon::Image
            })
            .size(metrics.icon())
            .text_color(parts::on_scrim(cx).opacity(0.6)),
        )
        .child(
            div()
                .text_size(metrics.text_secondary())
                .text_color(parts::on_scrim(cx).opacity(0.6))
                .child(crate::tr!(ThisFileCannotBeShownHere)),
        )
        .into_any_element()
}

fn step_button<F: Fn(&mut App) + 'static>(
    id: &'static str,
    icon: IconName,
    tooltip: &'static str,
    enabled: bool,
    ink: gpui::Hsla,
    on_click: F,
) -> impl IntoElement + use<F> {
    Button::new(id)
        .icon(Icon::new(icon).text_color(ink))
        .ghost()
        .rounded_full()
        .large()
        .tooltip(tooltip)
        .disabled(!enabled)
        .when(enabled, |button| button.cursor_pointer())
        .on_click(move |_, _window, cx| on_click(cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ActiveProductTheme as _;
    use gpui::{Context, Render, Window};

    #[test]
    fn copy_separates_original_image_from_caption() {
        let mut message = velo_core::fixtures::message("a", "fixture", "fallback");
        let mut media =
            velo_core::MediaContent::image(Arc::new(vec![1, 2]), "image/jpeg".into(), false);
        media.caption = Some("  नमस्ते\n🌿 مرحبا".into());
        media.data_is_preview = true;
        message.media = Some(media);
        assert_eq!(caption_text(&message), Some("  नमस्ते\n🌿 مرحبا"));
        assert!(image_format(&message).is_none());
        let media = message.media.as_mut().unwrap();
        media.data_is_preview = false;
        media.caption = Some(String::new());
        assert!(image_format(&message).is_some());
        assert_eq!(caption_text(&message), Some("fallback"));
        message.media.as_mut().unwrap().data = Arc::new(Vec::new());
        assert!(image_format(&message).is_none());
        message.revoked = true;
        assert!(caption_text(&message).is_none());
    }

    struct Fixture {
        loading: bool,
    }
    impl Render for Fixture {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            render_frame(
                None,
                None,
                None,
                false,
                self.loading,
                cx.product().metrics,
                cx,
            )
        }
    }

    #[gpui::test]
    fn loading_is_replaced_by_a_terminal_error_when_the_read_fails(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let (fixture, cx) = cx.add_window_view(|_, _| Fixture { loading: true });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("viewer-loading").is_some());
        assert!(cx.debug_bounds("viewer-unavailable").is_none());
        fixture.update(cx, |fixture, cx| {
            fixture.loading = false;
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("viewer-loading").is_none());
        assert!(cx.debug_bounds("viewer-unavailable").is_some());
    }
}
