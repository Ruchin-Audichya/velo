//! Files waiting to be sent, floating just above the message box.
//!
//! A picture stands there on its own rather than in the box, where it would
//! read as something being replied to. Nothing is uploaded before Send.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, Pixels, RenderImage, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window, div, img,
    prelude::FluentBuilder as _, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Icon, IconName};
use velo_core::OutgoingMedia;

use super::photo_edit::{self, CropArea, PhotoEdit, PhotoQuality};
use crate::app::WhatsAppApp;
use crate::components::file_badge::{FileKind, extension_label, file_badge};
use crate::components::{ProductIcon, ReplyDraft, parts};
use crate::platform::picker::{AttachmentCategory, Picked};
use crate::responsive::ResponsiveLayout;
use crate::theme::liquid_glass::{self, Surface};
use crate::theme::{ActiveProductTheme as _, Metrics};

/// One file waiting to be sent, and what is drawn for it.
pub struct WaitingFile {
    pub id: u64,
    pub file: Arc<Picked>,
    pub edit: PhotoEdit,
    /// How large the picture is, upright and before any edit.
    pub size: Option<(u32, u32)>,
    /// A small copy with the edits applied. The full picture is never kept
    /// decoded.
    pub image: Option<Arc<RenderImage>>,
    /// How long a video is.
    pub length: Option<Duration>,
    /// The small copy has to be drawn, or drawn again.
    pub stale: bool,
    /// Whether this is shown as a picture rather than as a file.
    pub drawable: bool,
}

impl WaitingFile {
    pub fn new(id: u64, file: Picked) -> Self {
        let size = matches!(file.kind, OutgoingMedia::Image | OutgoingMedia::Sticker)
            .then(|| photo_edit::upright_size(&file.bytes))
            .flatten();
        let drawable = match file.kind {
            OutgoingMedia::Image | OutgoingMedia::Sticker => size.is_some(),
            OutgoingMedia::Video | OutgoingMedia::Gif => true,
            OutgoingMedia::Document => false,
        };
        Self {
            id,
            file: Arc::new(file),
            edit: PhotoEdit::default(),
            size,
            image: None,
            length: None,
            stale: drawable,
            drawable,
        }
    }

    /// Whether it can be turned and cropped.
    pub fn editable(&self) -> bool {
        self.drawable && self.file.kind == OutgoingMedia::Image
    }

    fn is_video(&self) -> bool {
        matches!(self.file.kind, OutgoingMedia::Video | OutgoingMedia::Gif)
    }

    /// Width over height, with the edits.
    pub fn ratio(&self) -> f32 {
        self.size.map_or(4.0 / 3.0, |size| {
            let (width, height) = self.edit.size(size);
            width as f32 / height.max(1) as f32
        })
    }

    /// What the chat list says is waiting.
    pub fn label(&self) -> &str {
        match self.file.kind {
            OutgoingMedia::Image => crate::tr!(Photo),
            OutgoingMedia::Video | OutgoingMedia::Gif => crate::tr!(Video),
            _ => &self.file.file_name,
        }
    }

    /// `m:ss`, once the video has been read.
    pub fn length_label(&self) -> Option<String> {
        self.length.map(|length| {
            let seconds = length.as_secs_f64().round() as u64;
            format!("{}:{:02}", seconds / 60, seconds % 60)
        })
    }
}

/// Everything waiting in one chat.
#[derive(Default)]
pub struct WaitingFiles {
    pub files: Vec<WaitingFile>,
    /// The size photos go out at.
    pub quality: PhotoQuality,
    pub scroll: ScrollHandle,
    /// What they answer, while another chat is open.
    pub reply: Option<ReplyDraft>,
}

/// What drawing one file found out about it.
pub struct Drawn {
    pub image: Option<Arc<RenderImage>>,
    pub size: Option<(u32, u32)>,
    pub length: Option<Duration>,
}

/// Draw a file no larger than `long_edge`. Runs on the background executor.
///
/// # Errors
///
/// The file is not the picture or video it says it is.
pub fn draw(file: &Picked, edit: PhotoEdit, long_edge: u32) -> Result<Drawn, String> {
    if matches!(file.kind, OutgoingMedia::Video | OutgoingMedia::Gif) {
        let (frame, length) =
            crate::video::poster(&file.bytes).map_err(|error| error.to_string())?;
        let image = frame.as_deref().and_then(pixels).map(|frame| {
            let frame = image::DynamicImage::ImageRgba8(frame);
            bgra(if frame.width().max(frame.height()) > long_edge {
                frame.thumbnail(long_edge, long_edge).into_rgba8()
            } else {
                frame.into_rgba8()
            })
        });
        return Ok(Drawn {
            size: image.as_deref().map(dimensions),
            image,
            length: Some(length),
        });
    }
    let mut picture = photo_edit::preview(&file.bytes, edit, long_edge)?;
    for pixel in picture.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Drawn {
        image: Some(bgra(picture)),
        size: None,
        length: None,
    })
}

/// Pixels already in the order GPUI draws them.
fn bgra(pixels: image::RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
        pixels
    )]))
}

fn dimensions(image: &RenderImage) -> (u32, u32) {
    let size = image.size(0);
    (u32::from(size.width), u32::from(size.height))
}

fn pixels(image: &RenderImage) -> Option<image::RgbaImage> {
    let (width, height) = dimensions(image);
    image::RgbaImage::from_raw(width, height, image.as_bytes(0)?.to_vec())
}

/// The drawn picture, a number of quarter turns further clockwise.
pub fn turned(image: &Arc<RenderImage>, turns: u8) -> Arc<RenderImage> {
    let Some(from) = pixels(image).filter(|_| !turns.is_multiple_of(4)) else {
        return image.clone();
    };
    bgra(match turns % 4 {
        1 => image::imageops::rotate90(&from),
        2 => image::imageops::rotate180(&from),
        _ => image::imageops::rotate270(&from),
    })
}

/// The kept part of the drawn picture.
pub fn cut(image: &Arc<RenderImage>, area: CropArea) -> Arc<RenderImage> {
    let Some(from) = pixels(image) else {
        return image.clone();
    };
    let (x, y, width, height) = area.pixels(from.dimensions());
    bgra(image::imageops::crop_imm(&from, x, y, width, height).to_image())
}

/// Do something with a waiting file. A click gives the caret back to the
/// message box; the keyboard stays on the button it pressed.
pub(super) fn act(
    app: &Entity<WhatsAppApp>,
    action: impl Fn(&mut WhatsAppApp, &mut Context<WhatsAppApp>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let app = app.clone();
    move |event, window, cx| {
        cx.stop_propagation();
        let by_keyboard = event.is_keyboard();
        app.update(cx, |app, cx| {
            action(app, cx);
            if !by_keyboard {
                app.focus_after_file_tool(window, cx);
            }
        });
    }
}

/// The ground of what floats over the conversation: the message box's own.
pub(super) fn floating<T: Styled + gpui::prelude::FluentBuilder>(el: T, cx: &App) -> T {
    el.bg(cx.theme().popover)
        .when(!liquid_glass::active(cx), |el| el.shadow_md())
        .when(liquid_glass::active(cx), |el| {
            liquid_glass::glass_panel(el, Surface::Composer, cx)
        })
}

/// The round frame of one tool.
pub(super) fn tool_size(metrics: Metrics) -> Pixels {
    metrics.scaled(42.)
}

/// A pill holding tools.
pub(super) fn pill(padding: Pixels, cx: &App) -> gpui::Div {
    floating(
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(cx.product().metrics.space_xxs())
            .p(padding)
            .rounded_full()
            .occlude(),
        cx,
    )
}

pub(super) fn tool(
    id: &'static str,
    icon: impl Into<Icon>,
    label: &'static str,
    metrics: Metrics,
) -> Button {
    Button::new(id)
        .debug_selector(move || id.into())
        .ghost()
        .rounded_full()
        .size(tool_size(metrics))
        .cursor_pointer()
        .accessibility_label(label)
        .tooltip(label)
        .child(icon.into().size(metrics.icon()))
}

/// Standard or full quality, for every photo waiting in this chat.
pub(super) fn quality_tool(
    quality: PhotoQuality,
    app: &Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> Button {
    let on = quality == PhotoQuality::Hd;
    let accent = cx.theme().primary;
    Button::new("waiting-hd")
        .debug_selector(|| "waiting-hd".into())
        .ghost()
        .rounded_full()
        .size(tool_size(metrics))
        .cursor_pointer()
        .accessibility_label(crate::tr!(AttachQuality))
        .tooltip(crate::tr!(AttachQuality))
        .toggled(on)
        .when(on, |button| {
            button.bg(accent.opacity(0.24)).text_color(accent)
        })
        .child(
            div()
                .text_size(metrics.text_small())
                .font_weight(FontWeight::BOLD)
                .child("HD"),
        )
        .on_click(act(app, |app, cx| app.toggle_waiting_quality(cx)))
}

/// Full quality, crop and rotate for one photo.
pub(super) fn photo_tools(
    file: &WaitingFile,
    quality: PhotoQuality,
    app: &Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> Vec<Button> {
    let id = file.id;
    vec![
        quality_tool(quality, app, metrics, cx),
        tool(
            "waiting-crop",
            ProductIcon::Crop,
            crate::tr!(CropPhoto),
            metrics,
        )
        .on_click({
            let app = app.clone();
            move |_, _, cx| app.update(cx, |app, cx| app.open_crop(id, cx))
        }),
        tool(
            "waiting-rotate",
            ProductIcon::RotateCw,
            crate::tr!(AttachRotate),
            metrics,
        )
        .on_click(act(app, move |app, cx| app.rotate_waiting_photo(id, cx))),
    ]
}

/// To the nearest even pixel: a small icon keeps its shape only when it sits
/// on whole pixels in the middle of its button.
fn even(size: Pixels) -> Pixels {
    px((size.as_f32() / 2.).round() * 2.)
}

/// A round control on a picture.
fn on_picture(id: SharedString, label: String, metrics: Metrics, cx: &App) -> Button {
    let selector = id.to_string();
    Button::new(id)
        .debug_selector(move || selector)
        .ghost()
        .rounded_full()
        .size(even(metrics.scaled(28.)))
        // Its own padding would leave the icon a slit to be drawn in.
        .p_0()
        .cursor_pointer()
        .bg(parts::picture_backing(cx))
        .text_color(parts::on_scrim(cx))
        .accessibility_label(label.clone())
        .tooltip(label)
}

/// How much of its usual height a picture gets: less in a low window, so
/// the conversation stays readable above it.
fn room(layout: ResponsiveLayout) -> f32 {
    let metrics = layout.metrics();
    ((layout.viewport().height - metrics.scaled(400.)) / metrics.scaled(220.)).clamp(0.5, 1.0)
}

/// The box a picture is shown in.
fn tile_size(file: &WaitingFile, alone: bool, layout: ResponsiveLayout) -> (Pixels, Pixels) {
    let metrics = layout.metrics();
    let ratio = file.ratio();
    let (height, least, most) = if alone {
        // A tall picture may stand a little taller.
        let tall = ((1.0 - ratio) / 0.3).clamp(0.0, 1.0);
        (200. + 40. * tall, 130., 290.)
    } else {
        (132., 84., 190.)
    };
    let room = room(layout);
    let width = (height * ratio).clamp(least, most);
    (
        // Never too narrow for its two controls.
        metrics.scaled((width * room).max(76.)).round(),
        metrics.scaled(height * room).round(),
    )
}

fn card_height(metrics: &Metrics) -> Pixels {
    metrics.scaled(64.)
}

const NOTE_HEIGHT: f32 = 28.;

/// How much of the conversation the row covers, its gap to the message box
/// included.
pub fn waiting_height(waiting: &WaitingFiles, can_send: bool, layout: ResponsiveLayout) -> Pixels {
    let metrics = layout.metrics();
    let alone = waiting.files.len() == 1;
    let tallest = waiting
        .files
        .iter()
        .map(|file| {
            if file.drawable {
                tile_size(file, alone, layout).1
            } else {
                card_height(metrics)
            }
        })
        .fold(px(0.), Pixels::max);
    let column = if alone {
        px(0.)
    } else {
        column_height(waiting, metrics)
    };
    let note = if can_send {
        px(0.)
    } else {
        metrics.scaled(NOTE_HEIGHT) + metrics.space_md()
    };
    tallest.max(column) + note + metrics.space_md()
}

fn has_photo(waiting: &WaitingFiles) -> bool {
    waiting.files.iter().any(WaitingFile::editable)
}

/// Full quality over the plus, beside several files.
fn column_height(waiting: &WaitingFiles, metrics: &Metrics) -> Pixels {
    let plus = metrics.scaled(44.);
    if has_photo(waiting) {
        plus + metrics.space_sm() + tool_size(*metrics) + metrics.space_md()
    } else {
        plus
    }
}

fn render_tile(
    file: &WaitingFile,
    alone: bool,
    app: &Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> AnyElement {
    let metrics = *layout.metrics();
    let id = file.id;
    let (width, height) = tile_size(file, alone, layout);
    let radius = metrics.scaled(if alone { 22. } else { 20. });
    let inset = metrics.space_md();
    let open = act(app, move |app, cx| app.open_picture(id, cx));
    let show = crate::tr!(open_target, file.label());
    let badge: SharedString = format!("waiting-open-{id}").into();
    div()
        .id(("waiting-file", id))
        .debug_selector(move || format!("waiting-file-{id}"))
        .relative()
        .w(width)
        .h(height)
        .when(!alone, |tile| tile.flex_shrink_0())
        .when(alone, |tile| tile.min_w(metrics.scaled(96.)))
        .rounded(radius)
        .bg(cx.theme().secondary)
        .when(!liquid_glass::active(cx), |tile| tile.shadow_md())
        .occlude()
        .cursor_pointer()
        .on_click(act(app, move |app, cx| app.open_picture(id, cx)))
        .child(match file.image.clone() {
            Some(image) => img(crate::video::video_image(image))
                .debug_selector(move || format!("waiting-picture-{id}"))
                // Out of the flow: in it, a picture's own shape decides its
                // height, and a tall one runs out of the tile.
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded(radius)
                .into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(if file.is_video() {
                        ProductIcon::Film
                    } else {
                        ProductIcon::Image
                    })
                    .size(metrics.icon_media())
                    .text_color(parts::subtle(cx)),
                )
                .into_any_element(),
        })
        .child(
            div().absolute().top(inset).right(inset).child(
                on_picture(
                    format!("waiting-remove-{id}").into(),
                    crate::tr!(remove_file, file.label()),
                    metrics,
                    cx,
                )
                .child(Icon::new(IconName::Close).size(metrics.icon_small()))
                .on_click(act(app, move |app, cx| app.remove_waiting_file(id, cx))),
            ),
        )
        .child(
            div()
                .absolute()
                .bottom(inset)
                .left(inset)
                .child(if file.is_video() {
                    on_picture(badge, show, metrics, cx)
                        .w_auto()
                        .h(metrics.scaled(20.))
                        .px(metrics.space_sm())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(metrics.space_xs())
                                .text_size(metrics.text_meta())
                                .font_features(parts::tabular())
                                .child(Icon::new(ProductIcon::Play).size(metrics.scaled(10.)))
                                .children(file.length_label()),
                        )
                        .on_click(open)
                } else {
                    on_picture(badge, show, metrics, cx)
                        .child(Icon::new(ProductIcon::Expand).size(even(metrics.scaled(16.))))
                        .on_click(open)
                }),
        )
        .into_any_element()
}

/// A file with nothing to show: what it is, its name and its size.
fn render_card(
    file: &WaitingFile,
    app: &Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let id = file.id;
    let kind = match file.file.kind {
        OutgoingMedia::Image => FileKind::Image,
        OutgoingMedia::Video | OutgoingMedia::Gif => FileKind::Video,
        OutgoingMedia::Sticker => FileKind::Sticker,
        OutgoingMedia::Document => FileKind::Document,
    };
    let label = extension_label(&file.file.file_name, &file.file.mime_type);
    let name = file.file.file_name.clone();
    let remove = crate::tr!(remove_file, &name);
    floating(
        div()
            .id(("waiting-file", id))
            .debug_selector(move || format!("waiting-file-{id}"))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(metrics.scaled(11.))
            .w(metrics.scaled(232.))
            .h(card_height(&metrics))
            .pl(metrics.space_lg())
            .pr(metrics.space_md())
            .rounded(metrics.scaled(20.))
            .occlude(),
        cx,
    )
    .child(file_badge(kind, label.as_deref(), metrics.scaled(40.), cx))
    .child(
        parts::detail_stack()
            .child(
                parts::one_line()
                    .text_size(metrics.scaled(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .child(
                parts::one_line()
                    .text_size(metrics.text_small())
                    .text_color(parts::subtle(cx))
                    .child(crate::utils::format_size(file.file.size())),
            ),
    )
    .child(
        Button::new(SharedString::from(format!("waiting-remove-{id}")))
            .debug_selector(move || format!("waiting-remove-{id}"))
            .ghost()
            .rounded_full()
            .size(even(metrics.scaled(28.)))
            .p_0()
            .cursor_pointer()
            .text_color(parts::subtle(cx))
            .accessibility_label(remove.clone())
            .tooltip(remove)
            .child(Icon::new(IconName::Close).size(metrics.icon_small()))
            .on_click(act(app, move |app, cx| app.remove_waiting_file(id, cx))),
    )
    .into_any_element()
}

/// The row above the message box. Its empty parts let the conversation
/// under them be used.
pub fn render_waiting_files(
    waiting: &WaitingFiles,
    can_send: bool,
    app: &Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> AnyElement {
    let metrics = *layout.metrics();
    let alone = waiting.files.len() == 1;
    let mut items = waiting
        .files
        .iter()
        .map(|file| {
            if file.drawable {
                render_tile(file, alone, app, layout, cx)
            } else {
                render_card(file, app, metrics, cx)
            }
        })
        .collect::<Vec<_>>();
    let row = div().flex().items_end().min_w_0().gap(metrics.space_md());
    let row = if alone {
        row.children(items.pop()).children(
            waiting
                .files
                .first()
                .filter(|file| file.editable())
                .map(|file| {
                    pill(metrics.space_xs(), cx).children(photo_tools(
                        file,
                        waiting.quality,
                        app,
                        metrics,
                        cx,
                    ))
                }),
        )
    } else {
        let category = if waiting.files.iter().any(|file| file.drawable) {
            AttachmentCategory::PhotosVideos
        } else {
            AttachmentCategory::Document
        };
        row.child(
            div()
                .id("waiting-row")
                .debug_selector(|| "waiting-row".into())
                .min_w_0()
                .flex()
                .items_end()
                .gap(metrics.space_md())
                .overflow_x_scroll()
                .track_scroll(&waiting.scroll)
                .children(items),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .items_center()
                .gap(metrics.space_sm())
                .when(has_photo(waiting), |column| {
                    column.child(pill(metrics.space_xs(), cx).child(quality_tool(
                        waiting.quality,
                        app,
                        metrics,
                        cx,
                    )))
                })
                .child(
                    pill(px(0.), cx).child(
                        tool(
                            "waiting-add",
                            IconName::Plus,
                            crate::tr!(AddMoreFiles),
                            metrics,
                        )
                        .size(metrics.scaled(44.))
                        .on_click(act(app, move |app, cx| app.attach_category(category, cx))),
                    ),
                ),
        )
    };
    div()
        .debug_selector(|| "waiting-files".into())
        .flex()
        .flex_col()
        .justify_end()
        .items_start()
        .gap(metrics.space_md())
        .h(waiting_height(waiting, can_send, layout))
        .px(metrics.space_md() + metrics.space_sm())
        .pb(metrics.space_md())
        .when(!can_send, |column| column.child(offline_note(metrics, cx)))
        .child(row.max_w_full())
        .into_any_element()
}

/// Why Send would do nothing.
pub(super) fn offline_note(metrics: Metrics, cx: &App) -> AnyElement {
    floating(
        div()
            .debug_selector(|| "waiting-offline".into())
            .flex()
            .flex_shrink_0()
            .items_center()
            .max_w_full()
            .h(metrics.scaled(NOTE_HEIGHT))
            .px(metrics.space_lg())
            .rounded_full()
            .occlude(),
        cx,
    )
    .text_size(metrics.text_small())
    .text_color(cx.theme().foreground)
    .child(parts::one_line().child(crate::tr!(FilesCannotBeSentRightNowNotConnected)))
    .into_any_element()
}
