//! Files drawn as pages: the top of the first page, and under it what the file
//! is called and how large it is.
//!
//! Files somebody sends one after another stand together as one block, but each
//! stays a message of its own: it opens, downloads, wears its reactions and
//! answers a right-click as itself.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Corners, Div, Entity, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement, Pixels, Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled,
    StyledImage as _, div, img, prelude::FluentBuilder as _, px,
};
use gpui_component::button::Button;
use gpui_component::{ActiveTheme as _, Icon, IconName, v_flex};
use unicode_segmentation::UnicodeSegmentation as _;
use velo_core::{ChatMessage, MediaContent, MediaType};

use crate::app::WhatsAppApp;
use crate::app::file_tiles::{FileCommand, FileTask, FileTransfer, TransferStage};
use crate::app::message_menu::{Command, MenuEntry};
use crate::app::reactors::ReactionFace;
use crate::components::{ProductIcon, file_badge, parts};
use crate::platform::download::SUPPORTS_SAVED_FILE_ACTIONS;
use crate::responsive::ResponsiveLayout;
use crate::retained_image::RetainedImage;
use crate::theme::{ActiveProductTheme as _, Metrics};

/// One file, with what the app knows about it.
pub struct FileTile {
    pub message: Arc<ChatMessage>,
    pub page: Option<RetainedImage>,
    pub(crate) transfer: Option<FileTransfer>,
    pub saved: bool,
    pub pinned: bool,
    pub selected: bool,
    pub faces: HashMap<String, Vec<ReactionFace>>,
    /// The stickers among its reactions, as far as they are here.
    pub stickers: HashMap<String, RetainedImage>,
    /// When a jump ended at this file, while it is marked for that.
    pub pointed_out: Option<wacore::time::Instant>,
}

impl FileTile {
    pub fn of(message: Arc<ChatMessage>) -> Self {
        Self {
            message,
            page: None,
            transfer: None,
            saved: false,
            pinned: false,
            selected: false,
            faces: HashMap::new(),
            stickers: HashMap::new(),
            pointed_out: None,
        }
    }
}

/// Whether a message's media is drawn as a page. A sound sent as a file keeps
/// its player.
pub fn is_page(media: &MediaContent) -> bool {
    media.media_type == MediaType::Document && !media.is_audio_attachment()
}

/// What every tile of one row shares.
pub(super) struct Sheet<'a> {
    pub chat_jid: &'a SharedString,
    pub entity: Entity<WhatsAppApp>,
    pub layout: ResponsiveLayout,
    pub is_from_me: bool,
    pub bubble_bg: Hsla,
    pub selecting: bool,
    pub posting_blocked: Option<velo_core::PostingBlock>,
}

/// Where a tile stands and how it is cut.
struct Place {
    width: Pixels,
    /// The page at the left and the name beside it, over both columns.
    lying: bool,
    corners: Corners<Pixels>,
}

/// How wide a file on its own is.
pub(super) fn single_width(layout: &ResponsiveLayout) -> Pixels {
    layout
        .metrics()
        .file_tile_width()
        .min(layout.max_bubble_width())
}

/// A file on its own. The bubble around it has the surface and the corners, so
/// only those of the page are cut here.
///
/// `meta` has the time and with it the pin.
pub(super) fn render_single(
    mut tile: FileTile,
    page_corners: Corners<Pixels>,
    words_under: bool,
    meta: Option<AnyElement>,
    sheet: &Sheet,
    cx: &App,
) -> impl IntoElement + use<> {
    let place = Place {
        width: single_width(&sheet.layout),
        lying: false,
        corners: page_corners,
    };
    tile.pinned = false;
    render_tile(tile, &place, words_under, meta, sheet, cx)
}

/// How wide one of two columns is, and where each tile goes: the corners of the
/// block stay large, the ones inside it are tight.
fn places(count: usize, column: Pixels, outer: Corners<Pixels>, metrics: Metrics) -> Vec<Place> {
    let joint = metrics.file_tile_joint();
    (0..count)
        .map(|ix| {
            let lying = ix + 1 == count && count % 2 == 1;
            let left = ix % 2 == 0;
            let right = !left || lying;
            let first = ix < 2;
            let last = ix / 2 == (count - 1) / 2;
            let corner = |at_edge: bool, radius| if at_edge { radius } else { joint };
            Place {
                width: if lying {
                    column * 2. + metrics.file_tile_gap()
                } else {
                    column
                },
                lying,
                corners: Corners {
                    top_left: corner(first && left, outer.top_left),
                    top_right: corner(first && right, outer.top_right),
                    bottom_left: corner(last && left, outer.bottom_left),
                    bottom_right: corner(last && right, outer.bottom_right),
                },
            }
        })
        .collect()
}

/// Files sent together. `meta` is the time, which only the last one has.
pub(super) fn render_block(
    tiles: Vec<FileTile>,
    corners: Corners<Pixels>,
    meta: AnyElement,
    sheet: &Sheet,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = *sheet.layout.metrics();
    let gap = metrics.file_tile_gap();
    let column = metrics
        .file_column_width()
        .min((sheet.layout.max_bubble_width() - gap) * 0.5);
    let count = tiles.len();
    let mut meta = Some(meta);
    let mut drawn = tiles
        .into_iter()
        .zip(places(count, column, corners, metrics))
        .enumerate()
        .map(|(ix, (tile, place))| {
            let meta = if ix + 1 == count { meta.take() } else { None };
            let (selected, pointed_out) = (tile.selected, tile.pointed_out);
            let message = Arc::clone(&tile.message);
            let (saved, pinned) = (tile.saved, tile.pinned);
            let mark = SharedString::from(format!("point-out-file-{}", message.id));
            super::style_bubble_surface(
                super::rounded_corners(
                    render_tile(tile, &place, false, meta, sheet, cx),
                    place.corners,
                ),
                sheet.bubble_bg,
                sheet.is_from_me,
                false,
                cx,
            )
            .when(sheet.selecting && selected, |el| {
                el.child(
                    super::rounded_corners(div(), place.corners)
                        .absolute()
                        .inset_0()
                        .bg(cx.theme().primary.opacity(0.35)),
                )
                .child(
                    div()
                        .absolute()
                        .top(metrics.space_md())
                        .left(metrics.space_md())
                        .p(metrics.space_xs())
                        .rounded_full()
                        .bg(cx.theme().primary)
                        .child(
                            Icon::new(IconName::Check)
                                .size(metrics.icon_small())
                                .text_color(cx.theme().background),
                        ),
                )
            })
            .when_some(pointed_out, |el, at| {
                el.child(crate::motion::pointed_out(
                    super::rounded_corners(div(), place.corners)
                        .absolute()
                        .inset_0()
                        .bg(cx.theme().primary.opacity(0.3))
                        .debug_selector(|| "pointed-out".into()),
                    gpui::ElementId::Name(mark),
                    at,
                    cx.reduce_motion(),
                ))
            })
            .when(!sheet.selecting, |el| {
                let menu = super::message_menu(
                    &message,
                    sheet.chat_jid,
                    Arc::default(),
                    saved,
                    pinned,
                    super::answers(&message, sheet.chat_jid, sheet.posting_blocked).reply,
                );
                let entity = sheet.entity.clone();
                // Before the row hears it, which would offer the first file's
                // commands for this one.
                el.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    cx.stop_propagation();
                    let menu = menu.clone();
                    entity.update(cx, |app, cx| {
                        app.open_message_menu(&message.id, event.position, menu, window, cx);
                    });
                })
            })
            .into_any_element()
        })
        .collect::<Vec<_>>()
        .into_iter();
    let mut rows = Vec::with_capacity(count.div_ceil(2));
    while let Some(left) = drawn.next() {
        rows.push(div().flex().gap(gap).child(left).children(drawn.next()));
    }
    v_flex().gap(gap).children(rows)
}

fn render_tile(
    tile: FileTile,
    place: &Place,
    words_under: bool,
    meta: Option<AnyElement>,
    sheet: &Sheet,
    cx: &App,
) -> Stateful<Div> {
    let metrics = *sheet.layout.metrics();
    let message = &tile.message;
    let id = message.id.clone();
    let media = message.media.as_ref();
    let name = shown_name(media);
    let size = media
        .and_then(|media| media.downloadable.as_ref())
        .and_then(|file| super::media::format_bytes(file.file_length));
    let group = SharedString::from(format!("file-{id}"));
    let selector = SharedString::from(format!("file-tile-{id}"));

    let (page_width, words_width) = if place.lying {
        let page = metrics.file_page_beside().min(place.width * 0.45);
        (page, place.width - page - metrics.space_lg() * 2.)
    } else {
        (place.width, place.width - metrics.space_lg() * 2.)
    };
    let text_size = metrics.text_message().min(metrics.text_body());
    let label = [
        Some(name.clone()),
        size.clone(),
        tile.transfer.as_ref().map(|t| t.label.to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");

    let quiet = if sheet.is_from_me {
        cx.product().hsla(cx.product().ticks.sent.delivered)
    } else {
        parts::subtle(cx)
    };
    let detail = match &tile.transfer {
        Some(transfer) => match &transfer.amount {
            Some(amount) => amount.clone().into_any_element(),
            None => div().truncate().child(transfer.label).into_any_element(),
        },
        None => div()
            .truncate()
            .child(size.unwrap_or_else(|| crate::tr!(Document).to_owned()))
            .into_any_element(),
    };
    let failed = tile
        .transfer
        .as_ref()
        .is_some_and(|transfer| transfer.stage == TransferStage::Failed);

    let words = v_flex()
        .flex_1()
        .min_w_0()
        .px(metrics.space_lg())
        .pt(if place.lying {
            metrics.space_lg()
        } else {
            metrics.space_md()
        })
        .when(!words_under, |el| el.pb(metrics.space_md()))
        .child(
            div()
                .debug_selector(|| format!("file-name-{id}"))
                .w(words_width)
                .overflow_hidden()
                .line_clamp(2)
                .text_size(text_size)
                .line_height(gpui::relative(1.3))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(fitted_name(&name, text_size, words_width, cx)),
        )
        .child(
            div()
                .mt_auto()
                .pt(metrics.space_xxs())
                .flex()
                .items_end()
                .justify_between()
                .gap(metrics.space_sm())
                .child(
                    div()
                        .min_w_0()
                        .font_features(parts::tabular())
                        .text_size(metrics.text_small())
                        .text_color(if failed { cx.theme().danger } else { quiet })
                        .child(detail),
                )
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(metrics.space_xs())
                        .when(tile.pinned, |el| {
                            el.child(
                                Icon::new(ProductIcon::Pin)
                                    .size(metrics.icon_small())
                                    .text_color(quiet),
                            )
                        })
                        .children(meta),
                ),
        );

    div()
        .id(selector.clone())
        .debug_selector(move || selector.to_string())
        .group(group.clone())
        .relative()
        .flex_shrink_0()
        .flex()
        .w(place.width)
        .when(!place.lying, |el| el.flex_col())
        .cursor_pointer()
        .tab_index(0)
        .role(Role::Button)
        .aria_label(label)
        .focus_visible(|style| style.bg(cx.theme().primary.opacity(0.28)))
        // A click must not take the caret out of the message box.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .child(render_page(
            &tile, place, page_width, &group, &name, sheet, cx,
        ))
        .child(words)
        .on_click({
            let entity = sheet.entity.clone();
            let jid = sheet.chat_jid.clone();
            let selecting = sheet.selecting;
            move |_, _, cx| {
                cx.stop_propagation();
                entity.update(cx, |app, cx| {
                    if selecting {
                        app.toggle_selection(&jid, &id, cx);
                    } else {
                        app.open_file(&id, cx);
                    }
                });
            }
        })
}

/// The top of the page with what is done to the file, or its type in letters
/// where nobody sent a picture of it.
fn render_page(
    tile: &FileTile,
    place: &Place,
    width: Pixels,
    group: &SharedString,
    name: &str,
    sheet: &Sheet,
    cx: &App,
) -> Div {
    let metrics = *sheet.layout.metrics();
    let height = metrics.file_page_height();
    let corners = if place.lying {
        Corners {
            top_right: Pixels::ZERO,
            bottom_right: Pixels::ZERO,
            ..place.corners
        }
    } else {
        Corners {
            bottom_left: Pixels::ZERO,
            bottom_right: Pixels::ZERO,
            ..place.corners
        }
    };
    let id = &tile.message.id;
    let wash = |colour: Hsla| {
        super::rounded_corners(div(), corners)
            .absolute()
            .inset_0()
            .bg(colour)
    };
    let dark = cx.product().preset.is_dark();

    super::rounded_corners(div(), corners)
        .relative()
        .flex_shrink_0()
        .h(height)
        .map(|el| {
            if place.lying {
                el.w(width)
            } else {
                el.w_full()
            }
        })
        .map(|el| match &tile.page {
            Some(page) => el
                .bg(cx.theme().secondary)
                .child(
                    super::rounded_corners(img(page.page_source(width, height)), corners)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover)
                        .debug_selector(|| format!("file-page-{id}")),
                )
                // White paper glares in a dark conversation.
                .when(dark, |el| el.child(wash(parts::scrim(cx).opacity(0.12)))),
            None => {
                let mime = tile.message.media.as_ref().map_or("", |media| {
                    media
                        .downloadable
                        .as_ref()
                        .map_or(media.mime_type.as_str(), |file| &file.mime_type)
                });
                let label = file_badge::extension_label(name, mime);
                let (ground, ink) = if sheet.is_from_me {
                    let ink = cx.theme().foreground;
                    (parts::scrim(cx).opacity(if dark { 0.2 } else { 0.06 }), ink)
                } else {
                    let tint = file_badge::document_tint(label.as_deref(), cx);
                    (tint.opacity(0.13), tint)
                };
                el.bg(ground).flex().items_center().justify_center().child(
                    match label.as_deref().map(file_badge::type_letters) {
                        Some(letters) => div()
                            .text_size(metrics.text_file_type())
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(ink)
                            .child(letters.to_owned())
                            .into_any_element(),
                        None => Icon::new(ProductIcon::FileText)
                            .size(metrics.text_file_type() * 1.4)
                            .text_color(ink)
                            .into_any_element(),
                    },
                )
            }
        })
        .map(|el| match &tile.transfer {
            Some(transfer) => el.child(render_transfer(transfer, id, wash, sheet, cx)),
            None if sheet.selecting => el,
            None => {
                let entity = sheet.entity.clone();
                let target = id.clone();
                let button = control(
                    format!("file-download-{id}"),
                    Icon::from(ProductIcon::Download),
                    if SUPPORTS_SAVED_FILE_ACTIONS {
                        crate::tr!(DownloadToFolder)
                    } else {
                        crate::tr!(SaveToDownloads)
                    },
                    metrics,
                    cx,
                )
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    entity.update(cx, |app, cx| app.download_media(&target, cx));
                });
                el.child(
                    wash(parts::scrim(cx).opacity(0.3))
                        .invisible()
                        .group_hover(group.clone(), |style| style.visible()),
                )
                .child(
                    corner_control(button, id, metrics, cx)
                        // Not `invisible`: the keyboard has to reach it.
                        .opacity(0.)
                        .group_hover(group.clone(), |style| style.opacity(1.))
                        .in_focus(|style| style.opacity(1.)),
                )
            }
        })
        .when(!tile.message.reactions.is_empty(), |el| {
            el.child(
                div()
                    .absolute()
                    .top(metrics.space_md())
                    .right(metrics.space_md())
                    .max_w(width - metrics.space_md() * 2.)
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(metrics.space_xs())
                    .children(super::reactions::reaction_chips(
                        tile.message.reactions.clone(),
                        sheet.chat_jid.ends_with("@newsletter"),
                        tile.faces.clone(),
                        &tile.stickers,
                        sheet.chat_jid,
                        id,
                        sheet.entity.clone(),
                        metrics,
                        cx,
                    )),
            )
        })
}

/// A ring over the page with the way to stop it, or the way to try again.
fn render_transfer(
    transfer: &FileTransfer,
    id: &str,
    wash: impl Fn(Hsla) -> Div,
    sheet: &Sheet,
    cx: &App,
) -> AnyElement {
    let metrics = *sheet.layout.metrics();
    let act = |again: bool| {
        let handle = transfer.handle.clone();
        let entity = sheet.entity.clone();
        move |_: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut App| {
            cx.stop_propagation();
            if let Some(handle) = &handle {
                entity.update(cx, |app, cx| app.change_transfer(handle, again, cx));
            }
        }
    };
    if transfer.stage != TransferStage::Running {
        let again = control(
            format!("file-retry-{id}"),
            Icon::from(ProductIcon::RotateCw),
            if transfer.stage == TransferStage::Failed {
                crate::tr!(RetryNow)
            } else {
                crate::tr!(ResumeSave)
            },
            metrics,
            cx,
        )
        .on_click(act(true));
        return corner_control(again, id, metrics, cx).into_any_element();
    }
    let size = metrics.file_ring();
    wash(parts::scrim(cx).opacity(0.55))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .debug_selector(|| format!("file-ring-{id}"))
                .relative()
                .size(size)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(match transfer.ring.clone() {
                            Some(ring) => ring.into_any_element(),
                            None => parts::transfer_ring_of(
                                format!("file-turning-{id}").into(),
                                size,
                                parts::on_scrim(cx),
                                cx,
                            ),
                        }),
                )
                .when(transfer.handle.is_some(), |el| {
                    el.child(
                        control(
                            format!("file-stop-{id}"),
                            Icon::new(IconName::Close),
                            crate::tr!(Cancel),
                            metrics,
                            cx,
                        )
                        .on_click(act(false)),
                    )
                }),
        )
        .into_any_element()
}

fn control(id: String, icon: Icon, label: &'static str, metrics: Metrics, cx: &App) -> Button {
    parts::icon_button(
        SharedString::from(id),
        icon.size(metrics.icon()).text_color(parts::on_scrim(cx)),
        label,
        metrics.file_control(),
    )
    .tab_stop(true)
    .cursor_pointer()
}

/// A control on its own dark disc, bottom right of the page.
fn corner_control(button: Button, id: &str, metrics: Metrics, cx: &App) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("file-control-{id}")))
        .absolute()
        .right(metrics.space_md())
        .bottom(metrics.space_md())
        .rounded_full()
        .bg(parts::picture_backing(cx))
        .focusable()
        .child(button)
}

/// The commands a file has beside those of any message.
pub(super) fn commands(id: &SharedString, saved: bool) -> Vec<MenuEntry> {
    if !SUPPORTS_SAVED_FILE_ACTIONS {
        return Vec::new();
    }
    let entry = |command, label, icon, task| {
        let id = id.clone();
        MenuEntry::new(command, label, icon, FileCommand { id, task })
    };
    let mut entries = vec![
        entry(
            Command::OpenFile,
            crate::tr!(Open),
            IconName::ExternalLink,
            FileTask::Open,
        ),
        entry(
            Command::SaveAs,
            crate::tr!(SaveAs),
            IconName::Folder,
            FileTask::SaveAs,
        ),
    ];
    if !saved {
        entries.push(entry(
            Command::KeepInVelo,
            crate::tr!(KeepInVelo),
            IconName::HardDrive,
            FileTask::Keep,
        ));
    }
    entries
}

/// The file's name without what could make it read as another one: line breaks
/// and the marks that turn the direction of the letters after them.
fn shown_name(media: Option<&MediaContent>) -> String {
    let name: String = media
        .and_then(|media| media.file_name.as_deref())
        .unwrap_or_default()
        .chars()
        .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if name.trim().is_empty() {
        crate::tr!(Document).to_owned()
    } else {
        name
    }
}

/// The name as it fits in two lines of this width.
fn fitted_name(name: &str, size: Pixels, width: Pixels, cx: &App) -> SharedString {
    let font = gpui::Font {
        weight: gpui::FontWeight::SEMIBOLD,
        ..gpui::font(cx.theme().font_family.clone())
    };
    let mut wrapper = cx.text_system().line_wrapper(font, size);
    // The wrapper adds up single letters, and shaping may set them wider.
    let width = width - px(4.);
    shorten_middle(name, |name| {
        wrapper
            .wrap_line(
                &[gpui::LineFragment::text(name)],
                width,
                gpui::IndentAdjustment::NoIndent,
            )
            .count()
            < 2
    })
    .into()
}

/// Leave out the middle of a name until it fits, so that its end and extension
/// can still be read.
fn shorten_middle(name: &str, mut fits: impl FnMut(&str) -> bool) -> String {
    /// More letters than any tile has room for in two lines.
    const MOST: usize = 160;
    /// Longer than this it is no extension.
    const EXTENSION: usize = 8;

    if name.len() <= MOST * 8 && fits(name) {
        return name.to_owned();
    }
    let letters = name.graphemes(true);
    let head: Vec<&str> = letters.clone().take(MOST).collect();
    let mut tail: Vec<&str> = letters.rev().take(MOST).collect();
    tail.reverse();
    let extension = tail
        .iter()
        .rposition(|letter| *letter == ".")
        .map_or(0, |dot| tail.len() - dot);
    let extension = if extension <= EXTENSION { extension } else { 0 };

    let kept = |count: usize| {
        let end = (extension + 4).max(count / 3).min(count - 1);
        let start = head[..count - end].concat();
        let end = tail[tail.len() - end..].concat();
        format!("{}…{}", start.trim_end(), end.trim_start())
    };
    // The most letters that fit. Fewer than all of them, so that the two ends
    // never overlap.
    let (mut low, mut high) = (2, head.len().saturating_sub(1).max(2));
    if head.len() <= 2 {
        return name.to_owned();
    }
    while low < high {
        let middle = (low + high).div_ceil(2);
        if fits(&kept(middle)) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    kept(low)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::metrics::Density;

    fn fitting(letters: usize) -> impl FnMut(&str) -> bool {
        move |name: &str| name.graphemes(true).count() <= letters
    }

    #[test]
    fn a_long_name_keeps_its_end_and_extension() {
        assert_eq!(shorten_middle("Plan.pdf", fitting(20)), "Plan.pdf");
        let long = "Seating chart for the summer dinner, second version (final).docx";
        let short = shorten_middle(long, fitting(30));
        assert!(short.starts_with("Seating chart"), "{short}");
        assert!(short.ends_with("nal).docx"), "{short}");
        assert_eq!(short.matches('…').count(), 1);
        assert!(short.graphemes(true).count() <= 30);

        // No extension, and one that is none.
        let plain = shorten_middle("abcdefghijklmnopqrstuvwxyz", fitting(10));
        assert!(
            plain.starts_with("abc") && plain.ends_with("wxyz"),
            "{plain}"
        );
        let dotted = shorten_middle("a. very long sentence instead of a name", fitting(12));
        assert!(dotted.ends_with("name"), "{dotted}");
        // Nothing fits: something is still said.
        assert!(shorten_middle("abcdef.pdf", |_| false).contains('…'));
        assert_eq!(shorten_middle("ab", |_| false), "ab");
    }

    #[test]
    fn names_in_other_scripts_are_cut_between_letters() {
        for (name, extension) in [
            ("गर्मियों के रात्रिभोज की पूरी अतिथि सूची अंतिम.pdf", ".pdf"),
            (
                "قائمة الضيوف الكاملة لحفل العشاء الصيفي النهائية.pdf",
                ".pdf",
            ),
            (
                "夏の夕食会の招待客一覧と座席表の最終確認版です.xlsx",
                ".xlsx",
            ),
            ("👨‍👩‍👧‍👦👩🏽‍🍳🇧🇷👨‍👩‍👧‍👦👩🏽‍🍳🇧🇷👨‍👩‍👧‍👦👩🏽‍🍳🇧🇷👨‍👩‍👧‍👦👩🏽‍🍳🇧🇷👨‍👩‍👧‍👦👩🏽‍🍳🇧🇷.zip", ".zip"),
        ] {
            let short = shorten_middle(name, fitting(14));
            assert!(short.ends_with(extension), "{short}");
            let (start, end) = short.split_once('…').expect("shortened");
            let whole: Vec<&str> = name.graphemes(true).collect();
            let start: Vec<&str> = start.graphemes(true).collect();
            let end: Vec<&str> = end.graphemes(true).collect();
            assert_eq!(start, whole[..start.len()], "{short}");
            assert_eq!(end, whole[whole.len() - end.len()..], "{short}");
        }
    }

    #[test]
    fn a_name_cannot_hide_what_kind_of_file_it_is() {
        let media =
            MediaContent::document(String::new(), Some("bill\u{202e}fdp.exe\nmore".to_owned()));
        assert_eq!(shown_name(Some(&media)), "billfdp.exe more");
        let unnamed = MediaContent::document(String::new(), Some("  ".into()));
        assert_eq!(shown_name(Some(&unnamed)), crate::tr!(Document));
    }

    #[test]
    fn only_the_corners_of_the_block_are_large() {
        let metrics = Metrics::new(16.0, Density::Comfortable);
        let joint = metrics.file_tile_joint();
        let outer = Corners {
            top_left: px(18.),
            top_right: px(17.),
            bottom_right: px(16.),
            bottom_left: px(15.),
        };
        for count in 2..=7 {
            let places = places(count, px(200.), outer, metrics);
            let last = &places[count - 1];
            assert_eq!(places[0].corners.top_left, px(18.));
            assert_eq!(places[1].corners.top_right, px(17.));
            assert_eq!(last.corners.bottom_right, px(16.));
            assert_eq!(last.lying, count % 2 == 1);
            let left = if last.lying { last } else { &places[count - 2] };
            assert_eq!(left.corners.bottom_left, px(15.));
            if last.lying {
                assert_eq!(last.width, px(403.));
            }
            let large = places
                .iter()
                .flat_map(|p| {
                    let c = p.corners;
                    [c.top_left, c.top_right, c.bottom_left, c.bottom_right]
                })
                .filter(|radius| *radius != joint)
                .count();
            assert_eq!(large, 4, "{count}");
        }
    }
}
