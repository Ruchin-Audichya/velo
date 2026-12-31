//! Photos sent together, drawn as one block of tiles.
//!
//! The tiles stay separate messages: each opens, downloads, and answers a
//! right-click as itself.

use std::sync::Arc;

use gpui::{
    App, Corners, Div, Entity, InteractiveElement as _, IntoElement, MouseButton, ParentElement,
    Pixels, SharedString, Stateful, StatefulInteractiveElement as _, Styled, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::{ActiveTheme as _, Icon, IconName};

use crate::app::WhatsAppApp;
use crate::components::{ProductIcon, parts};
use crate::responsive::ResponsiveLayout;
use crate::retained_image::RetainedImage;
use crate::theme::Metrics;
use velo_core::ChatMessage;

/// More photos than this are counted on the last tile.
const MAX_TILES: usize = 4;

/// The photos of one album row, in the order they were sent.
pub struct Album(pub Vec<AlbumTile>);

/// One photo, with what the app knows about it.
pub struct AlbumTile {
    pub message: Arc<ChatMessage>,
    pub decoded_image: Option<RetainedImage>,
    pub is_downloading: bool,
    pub saved: bool,
    pub pinned: bool,
    pub selected: bool,
}

impl Album {
    pub fn ids(&self) -> Vec<String> {
        self.0.iter().map(|tile| tile.message.id.clone()).collect()
    }
}

/// Where each tile goes in a square of `side`: `(left, top, width, height)`.
fn tiles(count: usize, side: f32, gap: f32) -> Vec<(f32, f32, f32, f32)> {
    let half = ((side - gap) / 2.).max(0.);
    let far = half + gap;
    match count {
        0 => Vec::new(),
        1 => vec![(0., 0., side, side)],
        2 => vec![(0., 0., half, half), (far, 0., half, half)],
        3 => vec![
            (0., 0., half, half),
            (far, 0., half, half),
            (0., far, side, half),
        ],
        _ => vec![
            (0., 0., half, half),
            (far, 0., half, half),
            (0., far, half, half),
            (far, far, half, half),
        ],
    }
}

/// How much room an album takes, its gaps included.
pub(super) fn album_size(album: &Album, layout: &ResponsiveLayout) -> (f32, f32) {
    let side = layout.max_media_size();
    let gap = f32::from(layout.metrics().space_xxs());
    let height = tiles(album.0.len(), side, gap)
        .iter()
        .map(|(_, top, _, height)| top + height)
        .fold(0., f32::max);
    (side, height)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_album(
    album: &Album,
    chat_jid: &SharedString,
    posting_blocked: Option<velo_core::PostingBlock>,
    selecting: bool,
    corners: Corners<Pixels>,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();
    let (side, height) = album_size(album, &layout);
    let places = tiles(album.0.len(), side, f32::from(metrics.space_xxs()));
    let hidden = album.0.len().saturating_sub(MAX_TILES);

    super::rounded_corners(div(), corners)
        .relative()
        .w(px(side))
        .h(px(height))
        .overflow_hidden()
        .children(album.0.iter().zip(places).enumerate().map(
            |(ix, (tile, (left, top, width, height)))| {
                let more = if ix + 1 == MAX_TILES { hidden } else { 0 };
                // While choosing, the last tile stands for those behind it.
                let ids: Vec<String> = album.0[ix..]
                    .iter()
                    .take(more + 1)
                    .map(|tile| tile.message.id.clone())
                    .collect();
                let selected = album.0[ix..]
                    .iter()
                    .take(more + 1)
                    .all(|tile| tile.selected);
                render_tile(tile, px(width), px(height), more, metrics, cx)
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .when(selecting && selected, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .bg(cx.theme().primary.opacity(0.35)),
                        )
                        .child(
                            corner(metrics).top_0().right_0().child(
                                Icon::new(IconName::Check)
                                    .size(metrics.icon_small())
                                    .text_color(parts::on_scrim(cx)),
                            ),
                        )
                    })
                    .on_click({
                        let entity = entity.clone();
                        let jid = chat_jid.clone();
                        let id = tile.message.id.clone();
                        move |_, window, cx| {
                            cx.stop_propagation();
                            entity.update(cx, |app, cx| {
                                if selecting {
                                    app.toggle_selections(&jid, &ids, cx);
                                } else {
                                    app.open_media_viewer(&id, window, cx);
                                }
                            });
                        }
                    })
                    .when(!selecting, |el| {
                        let id = tile.message.id.clone();
                        let menu = super::message_menu(
                            &tile.message,
                            chat_jid,
                            Arc::default(),
                            tile.saved,
                            tile.pinned,
                            super::answers(&tile.message, chat_jid, posting_blocked).reply,
                        );
                        let entity = entity.clone();
                        // Before the row hears it, which would offer the
                        // first photo's commands for this one.
                        el.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                            cx.stop_propagation();
                            let menu = menu.clone();
                            entity.update(cx, |app, cx| {
                                app.open_message_menu(&id, event.position, menu, window, cx);
                            });
                        })
                    })
            },
        ))
}

fn render_tile(
    tile: &AlbumTile,
    width: Pixels,
    height: Pixels,
    more: usize,
    metrics: Metrics,
    cx: &App,
) -> Stateful<Div> {
    let id = &tile.message.id;
    let selector: SharedString = format!("album-tile-{id}").into();
    let media = tile.message.media.as_ref();
    let pending = media.is_some_and(|media| {
        (media.data_is_preview || media.data.is_empty()) && media.downloadable.is_some()
    });
    let reactions = reactions(&tile.message);

    div()
        .id(selector.clone())
        .when(cfg!(test), move |el| {
            el.debug_selector(move || selector.to_string())
        })
        .w(width)
        .h(height)
        .overflow_hidden()
        .cursor_pointer()
        .bg(cx.theme().secondary)
        .children(tile.decoded_image.as_ref().map(|image| {
            let source = if pending {
                image.preview_source(true)
            } else {
                image.tile_source(true)
            };
            super::cards::cover(source, width, height)
        }))
        .when(more == 0 && (pending || tile.is_downloading), |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .p(metrics.space_sm())
                            .rounded_full()
                            .bg(parts::scrim(cx))
                            .child(if tile.is_downloading {
                                parts::transfer_ring(format!("album-ring-{id}").into(), cx)
                            } else {
                                Icon::from(ProductIcon::Download)
                                    .size(metrics.icon_small())
                                    .text_color(parts::on_scrim(cx))
                                    .into_any_element()
                            }),
                    ),
            )
        })
        .when(more > 0, |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    // Lighter than the wash: the fourth photo is still there.
                    .bg(parts::scrim(cx).opacity(0.65))
                    .text_size(metrics.text_title())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(parts::on_scrim(cx))
                    .child(SharedString::from(format!("+{more}"))),
            )
        })
        .children(reactions.map(|reactions| {
            corner(metrics)
                .bottom_0()
                .left_0()
                .text_size(metrics.text_small())
                .text_color(parts::on_scrim(cx))
                .bg(parts::scrim(cx))
                .child(reactions)
        }))
}

fn corner(metrics: Metrics) -> Div {
    div()
        .absolute()
        .m(metrics.space_xs())
        .px(metrics.space_xs())
        .rounded_full()
}

/// "👍 ❤️ 3": what was put on one photo, and by how many when more than one.
fn reactions(message: &ChatMessage) -> Option<SharedString> {
    let mut emoji: Vec<_> = message
        .reactions
        .iter()
        .filter(|(_, from)| !from.is_empty())
        .collect();
    emoji.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));
    let total: usize = emoji.iter().map(|(_, from)| from.len()).sum();
    let mut shown: Vec<String> = emoji
        .iter()
        .take(3)
        .map(|(reaction, _)| {
            if velo_core::is_sticker_reaction(reaction) {
                crate::tr!(StickerText).to_owned()
            } else {
                (*reaction).clone()
            }
        })
        .collect();
    if total > 1 {
        shown.push(total.to_string());
    }
    (total > 0).then(|| shown.join(" ").into())
}

#[cfg(test)]
mod tests {
    use super::tiles;

    #[test]
    fn tiles_fill_the_block_without_overlapping() {
        for count in [2, 3, 4, 7] {
            let places = tiles(count, 300., 2.);
            assert_eq!(places.len(), count.min(super::MAX_TILES));
            for (ix, a) in places.iter().enumerate() {
                assert!(a.0 + a.2 <= 300. && a.1 + a.3 <= 300., "{count}: inside");
                for b in &places[ix + 1..] {
                    let apart =
                        a.0 + a.2 < b.0 || b.0 + b.2 < a.0 || a.1 + a.3 < b.1 || b.1 + b.3 < a.1;
                    assert!(apart, "{count}: {a:?} over {b:?}");
                }
            }
        }
    }
}
