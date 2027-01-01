//! The timeline: dividers, bubbles, and the typing indicator.
//!
//! Every row measures itself. That is the whole design: `gpui::list` lays a
//! row out and asks how tall it turned out, so nothing anywhere has to
//! predict what a bubble will become. The list this replaced needed each
//! height up front, which meant a table of guesses in `app/messages.rs` and a
//! renderer here that had to agree with it — and when they disagreed, which
//! was often, bubbles overlapped or drifted apart.
//!
//! Anchored at the bottom, because a conversation is read from its end: that
//! is also what opens a chat on its newest message rather than its oldest.

use crate::theme::liquid_glass::{self, Surface};
use std::sync::Arc;

use gpui::{
    AnyElement, App, AvailableSpace, Entity, InteractiveElement as _, IntoElement, ListAlignment,
    ListState, ParentElement, SharedString, StatefulInteractiveElement as _, Styled, canvas, div,
    list, prelude::FluentBuilder as _, size,
};
use gpui_component::ActiveTheme as _;
use gpui_component::scroll::Scrollbar;

use crate::app::BubbleIds;
use crate::app::people::ask_for_people;
use crate::app::{MessageListCache, TimelineItem, WhatsAppApp};
use crate::components::message_bubble::{
    Album, AlbumTile, AudioProgress, BubbleProps, FileTile, bubble_corners, files,
    render_encryption_notice, rounded_corners, style_bubble_surface,
};
use crate::components::parts;
use crate::components::run_pictures::{self, PicturePlace};
use crate::components::{Avatar, BubbleText, EmptyState, ProductIcon, render_message_bubble};
use crate::responsive::ResponsiveLayout;
use crate::theme::metrics::MESSAGE_LEADING;
use crate::theme::{ActiveProductTheme as _, Metrics};
use crate::utils::format_date_divider;

use velo_core::{ComposingKind, MediaType, TypingSummary};

/// A list state for a conversation, anchored at its newest row.
///
/// The overdraw is a screen either way — enough that a flick does not land on
/// blank space while the rows under it are measured, and bounded so a long
/// conversation is still only laying out what is near the reader. "A screen"
/// is a claim about the rows, so it comes off the rem scale like the row
/// heights do rather than sitting at a pixel count.
pub fn new_timeline_state(item_count: usize, metrics: Metrics) -> ListState {
    ListState::new(
        item_count,
        ListAlignment::Bottom,
        metrics.timeline_overdraw(),
    )
}

/// Whether any of the newest message, which is `row`, can be seen.
///
/// Asked of the rows as they were laid out. `underlap` is how much of the
/// list's foot lies behind the message box, where a row is laid out but cannot
/// be read.
fn newest_in_view(state: &ListState, row: usize, underlap: gpui::Pixels) -> bool {
    // A list resting at its foot reports the row past its last one.
    if state.logical_scroll_top().item_ix >= row {
        return true;
    }
    // A row too far below to have been measured has no bounds.
    state
        .bounds_for_item(row)
        .is_some_and(|bounds| bounds.top() < state.viewport_bounds().bottom() - underlap)
}

/// Replace a scroll position above a row, which is how a row is put below the
/// bar with the name, with the same place counted from the row it falls in.
///
/// The list draws nothing above the row it is scrolled to, and only a layout
/// tells how tall the rows up there are.
fn settle_scroll_top(state: &ListState) -> bool {
    let top = state.logical_scroll_top();
    if top.offset_in_item >= gpui::Pixels::ZERO {
        return false;
    }
    state.scroll_to(gpui::ListOffset {
        item_ix: top.item_ix,
        offset_in_item: gpui::Pixels::ZERO,
    });
    state.scroll_by(top.offset_in_item);
    true
}

/// The chat's wallpaper, as a layer under the timeline and both its bars.
///
/// All stand on one sheet of it: a bar grows with a search, a reply or the
/// emoji tray, and what shows around it has to stay the conversation.
pub fn render_chat_backdrop(empty: bool, cx: &App) -> gpui::Div {
    let theme = cx.product();
    if liquid_glass::active(cx) {
        // The same scene spans both the header and timeline.
        return div().absolute().inset_0();
    }
    // Classic can share the window backdrop. Explicit artwork keeps its
    // original paint, and Plain always opts out of transparency.
    if crate::theme::material::native_enabled(cx)
        && theme.wallpaper == crate::theme::wallpaper::Wallpaper::Classic
    {
        return div()
            .absolute()
            .inset_0()
            .bg(theme.hsla(theme.palette.background).opacity(0.025));
    }
    theme
        .wallpaper
        .paint(&theme.palette, theme.preset, theme.doodle_size)
        .absolute()
        .inset_0()
        .opacity(crate::theme::material::wallpaper_opacity(cx))
        // An empty conversation has a sentence to read over the artwork.
        .when(empty && theme.wallpaper.image().is_some(), |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(cx.theme().background.opacity(0.86)),
            )
        })
}

/// The conversation, as one frame draws it.
///
/// Three things share the pane and each takes its position from a different
/// place. The rows come from the cache, already woven with their dividers.
/// The gutter is theirs rather than the list's, because `gpui::list` ignores
/// the horizontal half of its own padding and a container that carries it
/// instead moves the list — and the scrollbar with it. And the bar goes over
/// the bounds `state` reports, so the overlay it sits in only has to cover
/// the pane.
///
/// `overlap` and `underlap` are how much of its head and foot lie behind the
/// bars floating over it.
#[allow(clippy::too_many_arguments)]
pub fn render_message_list(
    cache: MessageListCache,
    state: &ListState,
    entity: Entity<WhatsAppApp>,
    chat_jid: SharedString,
    is_group: bool,
    // Posts in the middle, without the senders' pictures.
    announcements: bool,
    is_own_number: bool,
    // There are messages, and they are on their way: said by drawing nothing,
    // because "No messages yet" would be wrong for the moment it shows.
    awaiting: bool,
    layout: ResponsiveLayout,
    overlap: gpui::Pixels,
    underlap: gpui::Pixels,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();

    // What the list holds, not what the chat holds. In a conversation with no
    // history the other side may still be typing, and that row is the only
    // thing on screen with anything to say — drawn as an empty state instead,
    // the window said "No messages yet" over a live indicator, and the list
    // had already been synchronized to one row.
    if cache.items.is_empty() && awaiting {
        return div().flex_1().min_h_0().relative().into_any_element();
    }
    if cache.items.is_empty() {
        return div()
            .flex_1()
            .min_h_0()
            .flex()
            .justify_center()
            .items_center()
            .p(metrics.space_xxxl())
            .pt(metrics.space_xxxl() + overlap)
            .pb(metrics.space_xxxl() + underlap)
            .relative()
            .child({
                let empty = EmptyState::new(crate::tr!(NoMessagesYet))
                    .artwork(super::Artwork::Talk)
                    .description(crate::tr!(SaySomethingToStartThisConversation));
                if liquid_glass::active(cx) {
                    liquid_glass::glass_panel(
                        div()
                            .rounded(metrics.radius_xl())
                            .p(metrics.space_xl())
                            .child(empty),
                        Surface::Popover,
                        cx,
                    )
                    .into_any_element()
                } else {
                    empty.into_any_element()
                }
            })
            .into_any_element();
    }

    let messages = Arc::clone(&cache.messages);
    let ids = Arc::clone(&cache.ids);
    let text = Arc::clone(&cache.text);
    let items = Arc::clone(&cache.items);

    let gutter = layout.conversation_padding();
    let media_state = state.clone();
    let media_items = Arc::clone(&items);
    let media_messages = Arc::clone(&messages);
    let media_entity = entity.clone();
    let media_chat = chat_jid.clone();
    let picture_entity = entity.clone();
    let head = layout.conversation_gap() + overlap;
    // A row passes behind a bar and is cut there, where the bar's round ends
    // are at their widest: nothing of it shows in the gap on the far side.
    let hidden = |cover: gpui::Pixels| (cover - metrics.composer_radius()).max(gpui::Pixels::ZERO);
    let (hidden_head, hidden_foot) = (hidden(overlap), hidden(underlap));
    let newest_row = items
        .iter()
        .rposition(|item| matches!(item, TimelineItem::Message { .. }));

    // The gutter is each row's, not the list's. `gpui::list` honours the
    // vertical half of its own padding and lays every row out at the left edge
    // of its bounds regardless of the horizontal half, so asking the list for
    // `px` left the bubbles flush against the window — and putting it on a
    // container around the list moved the *list* inwards instead, which is a
    // different thing again: the list's bounds are what its scrollbar paints
    // itself over, so a gutter there hung the scrollbar a gutter's width inside
    // the pane, floating over the conversation rather than at its edge.
    let rows = list(state.clone(), move |ix, _window, cx| {
        let picture_place = (is_group && !announcements)
            .then(|| run_pictures::place_in(ix, &items, &messages, &ids, &chat_jid, &entity, cx))
            .flatten();
        div()
            .relative()
            .w_full()
            .px(gutter)
            // The room at the head is the first row's: inside padding
            // of the list's own, a row that has scrolled past would
            // vanish instead of passing behind the bar.
            .when(ix == 0, |row| row.pt(head))
            .child(render_row(
                &items,
                &messages,
                &ids,
                &text,
                ix,
                &entity,
                &chat_jid,
                is_group,
                announcements,
                is_own_number,
                picture_place.clone(),
                layout,
                metrics,
                cx,
            ))
            .children(picture_place.map(PicturePlace::measured))
            .into_any_element()
    })
    .size_full()
    .pb(layout.conversation_gap() + underlap);
    let sender_pictures = (is_group && !announcements).then(|| {
        run_pictures::layer(
            &cache,
            state.clone(),
            picture_entity,
            layout.conversation_gap() + underlap,
            metrics.avatar_inline(),
        )
    });

    div()
        .flex_1()
        .min_h_0()
        .relative()
        .overflow_hidden()
        // The rows are looked at from out here, by where the list says it placed
        // them. A listener on a row would have the list drop what it holds of
        // its rows and draw them all again while it scrolls.
        .on_children_prepainted(move |_, _, cx| {
            let pane = media_state.viewport_bounds();
            media_entity
                .read(cx)
                .timeline_in_sight
                .set(Some(gpui::Bounds::from_corners(
                    pane.origin + gpui::point(gpui::Pixels::ZERO, hidden_head),
                    pane.bottom_right() - gpui::point(gpui::Pixels::ZERO, hidden_foot),
                )));
            if media_entity.read(cx).wants_older_timeline(&media_chat, cx) {
                let entity = media_entity.clone();
                let jid = media_chat.clone();
                cx.defer(move |cx| entity.update(cx, |app, cx| app.want_older_messages(&jid, cx)));
            }
            // After every layout rather than on scrolling alone: opening a
            // chat, a new message and a resized window move the foot too.
            let away = newest_row.is_some_and(|row| !newest_in_view(&media_state, row, underlap));
            if media_entity.read(cx).latest_changed(&media_chat, away) {
                let entity = media_entity.clone();
                let jid = media_chat.clone();
                cx.defer(move |cx| {
                    entity.update(cx, |app, cx| app.note_away_from_latest(&jid, away, cx))
                });
            }
            if media_state.logical_scroll_top().offset_in_item < gpui::Pixels::ZERO {
                let state = media_state.clone();
                let entity = media_entity.clone();
                cx.defer(move |cx| {
                    if settle_scroll_top(&state) {
                        entity.update(cx, |_, cx| cx.notify());
                    }
                });
            }
            if !media_entity
                .read(cx)
                .media_cache()
                .is_some_and(|cache| cache.defers_message_media())
            {
                return;
            }
            let viewport = media_state.viewport_bounds();
            let app = media_entity.read(cx);
            let mut visible: Vec<(usize, String)> = media_state
                .placed_items()
                .into_iter()
                .filter(|(_, row)| row.bottom() > viewport.top() && row.top() < viewport.bottom())
                .filter_map(|(row, _)| match media_items.get(row)? {
                    TimelineItem::Message { ix, album, .. } => Some((ix, album)),
                    _ => None,
                })
                // An album names its first photo again.
                .flat_map(|(ix, album)| std::iter::once(ix).chain(album.iter().skip(1)))
                .filter_map(|ix| Some((*ix, media_messages.get(*ix)?)))
                .filter(|(_, message)| app.has_deferred_media_reference(message))
                .map(|(ix, message)| (ix, message.id.clone()))
                .collect();
            visible.sort();
            visible.dedup();
            if !app.visible_media_is_news(&media_chat, &visible, cx) {
                return;
            }
            let entity = media_entity.clone();
            let jid = media_chat.to_string();
            cx.defer(move |cx| {
                entity.update(cx, |app, cx| app.note_visible_media_at(jid, visible, cx))
            });
        })
        .child(
            div()
                .absolute()
                .size_0()
                .child(crate::components::rich_text_selection::RetainedSelectionKeepalive),
        )
        .child(clip_behind_bars(
            div()
                .size_full()
                .child(rows)
                // After the rows, to stand where this frame laid them out.
                .children(sender_pictures),
            hidden_head,
            hidden_foot,
        ))
        // A conversation scrolls as much as the sidebar does and said so with
        // nothing: how far back a reader is in a history that keeps growing
        // upwards as they page through it is exactly what a scrollbar is for.
        // The list's own state is the handle, because a self-measuring list is
        // the only thing that knows how tall its rows turned out.
        //
        // Left to itself the bar covers the bounds that handle reports, and the
        // list runs on behind both floating bars. So it takes this overlay's
        // instead, which lies between them, and counts the hidden strips out of
        // the content too: the thumb still reaches both ends.
        .child(
            div()
                .absolute()
                .inset_0()
                .top(overlap)
                .bottom(underlap)
                .debug_selector(|| "timeline-scrollbar".into())
                .child(
                    Scrollbar::vertical(state)
                        .viewport_from_layout()
                        .scroll_size(gpui::size(
                            state.viewport_bounds().size.width,
                            state.viewport_bounds().size.height
                                + state.max_offset_for_scrollbar().y
                                - overlap
                                - underlap,
                        )),
                ),
        )
        .when(!cx.reduce_motion() && cache.items.len() > 8, |el| {
            let list = state.clone();
            let items = Arc::clone(&cache.items);
            // Decided after the rows are placed, because only then is it known
            // which day shows below the bar with the name, and whether that
            // day's own heading is on screen.
            el.child(
                canvas(
                    move |bounds, window, cx| {
                        // Opening the sticker tray shortens the viewport. At the
                        // latest message a floating date would cover the first
                        // readable line even without scrolling.
                        if newest_row.is_none_or(|row| newest_in_view(&list, row, underlap)) {
                            return None;
                        }
                        let line = list.viewport_bounds().top() + overlap;
                        let mut top = list.logical_scroll_top().item_ix;
                        while list
                            .bounds_for_item(top)
                            .is_some_and(|row| row.bottom() <= line)
                        {
                            top += 1;
                        }
                        let (_, label) = sticky_date(&items, top)?;
                        let width = bounds.size.width;
                        let mut pill =
                            render_floating_date(label, width, metrics, cx).into_any_element();
                        let pill_size = pill.layout_as_root(
                            size(AvailableSpace::Definite(width), AvailableSpace::MinContent),
                            window,
                            cx,
                        );
                        // A heading passing through takes the pill's place, its
                        // own day's as it leaves and the next day's as it comes,
                        // so the two are never seen at once. The unread label is
                        // spared as well: a chat opens with it right there.
                        let heading_shows = list.placed_items().iter().any(|(ix, row)| {
                            matches!(
                                items.get(*ix),
                                Some(
                                    TimelineItem::DateDivider(_)
                                        | TimelineItem::UnreadDivider { .. }
                                )
                            ) && row.bottom() - metrics.space_lg() > line
                                && row.top() + metrics.space_lg() < bounds.top() + pill_size.height
                        });
                        if heading_shows {
                            return None;
                        }
                        pill.prepaint_at(bounds.origin, window, cx);
                        Some(pill)
                    },
                    |_, pill, window, cx| {
                        if let Some(mut pill) = pill {
                            pill.paint(window, cx);
                        }
                    },
                )
                .absolute()
                // As far below the bar as the bar is from the edge.
                .top(overlap + layout.bar_inset())
                .left_0()
                .right_0(),
            )
        })
        .into_any_element()
}

/// Draw `rows` cut off this far from the head and the foot of the pane, while
/// they keep the whole pane to lay themselves out in.
fn clip_behind_bars(
    rows: impl IntoElement,
    head: gpui::Pixels,
    foot: gpui::Pixels,
) -> impl IntoElement {
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(head)
        .bottom(foot)
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(-head)
                .bottom(-foot)
                .child(rows),
        )
}

/// The day of the row at `top`: which row is its heading, and what it says.
///
/// At its end the list reports one past the last row, which is the last day.
fn sticky_date(items: &[TimelineItem], top: usize) -> Option<(usize, String)> {
    if top == 0 {
        return None;
    }
    let shown = items.len().min(top.saturating_add(1));
    items[..shown]
        .iter()
        .enumerate()
        .rev()
        .find_map(|(ix, item)| match item {
            TimelineItem::DateDivider(at) => Some((ix, format_date_divider(at))),
            _ => None,
        })
}

/// The day being read, floating over the messages.
///
/// The fill and shadow of a floating card rather than a heading's: it covers
/// text, and in the colour of a received bubble it looked like a hole in one.
fn render_floating_date(
    label: String,
    width: gpui::Pixels,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    div().w(width).flex().justify_center().child(
        div()
            .debug_selector(|| "floating-date".into())
            .px(metrics.space_lg())
            .py(metrics.space_xs())
            .rounded_full()
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .when(!liquid_glass::active(cx), |el| el.shadow_md())
            .font_features(crate::components::parts::tabular())
            .text_size(metrics.text_micro())
            .text_color(parts::subtle(cx))
            .map(|el| liquid_glass::glass_panel(el, Surface::Popover, cx))
            .child(label),
    )
}

/// One row, whatever kind it is.
///
/// Reads what it needs from the app *here*, once. The list has the app
/// checked out to call this, so a bubble that reached back for the same
/// entity would panic — everything they need travels in through props.
#[allow(clippy::too_many_arguments)]
fn render_row(
    items: &[TimelineItem],
    messages: &[Arc<velo_core::ChatMessage>],
    ids: &[BubbleIds],
    text: &[BubbleText],
    ix: usize,
    entity: &Entity<WhatsAppApp>,
    chat_jid: &SharedString,
    is_group: bool,
    announcements: bool,
    is_own_number: bool,
    picture_place: Option<PicturePlace>,
    layout: ResponsiveLayout,
    metrics: Metrics,
    cx: &mut App,
) -> AnyElement {
    let Some(item) = items.get(ix) else {
        // The list asked for a row that is no longer there. Only reachable
        // for a frame after a splice, and an empty row is the honest answer.
        return div().into_any_element();
    };

    match item {
        TimelineItem::DateDivider(at) => render_date_divider(*at, metrics, cx).into_any_element(),
        TimelineItem::UnreadDivider { count } => {
            render_unread_divider(*count, metrics, cx).into_any_element()
        }
        TimelineItem::Typing(summary) => {
            let pictures = if is_group {
                let typists = summary.typists.iter().map(|typist| &typist.jid);
                ask_for_people(entity, typists.clone(), cx);
                let app = entity.read(cx);
                typists.map(|jid| app.person_picture(jid)).collect()
            } else {
                Vec::new()
            };
            // Whether the row above is a bubble of the same person.
            let meets_above = matches!(
                ix.checked_sub(1).and_then(|above| items.get(above)),
                Some(TimelineItem::Message {
                    meets_below: true,
                    ..
                })
            );
            render_typing(summary, pictures, is_group, meets_above, metrics, cx).into_any_element()
        }
        TimelineItem::Encryption => div()
            .w_full()
            .flex()
            .justify_center()
            .py(metrics.space_md())
            .child(render_encryption_notice(metrics, cx))
            .into_any_element(),
        TimelineItem::Message {
            ix,
            starts_run,
            ends_run: _,
            album,
            meets_above,
            meets_below,
        } => {
            // `ids` is built from these same messages and indexed the same
            // way, so the two are asked for together: a row that cannot find
            // one cannot find the other either.
            let (Some(msg), Some(ids), Some(text)) =
                (messages.get(*ix), ids.get(*ix), text.get(*ix))
            else {
                return div().into_any_element();
            };
            let message_id = &msg.id;
            request_media(msg, chat_jid, entity, cx);
            for photo in album.iter().skip(1).filter_map(|ix| messages.get(*ix)) {
                request_media(photo, chat_jid, entity, cx);
            }

            if picture_place.is_some() {
                ask_for_people(entity, [&msg.sender], cx);
            }

            let app = entity.read(cx);
            // Decoded once and reused: stickers additionally need the stable
            // Arc for animation state.
            //
            // A video's poster too, and it was the one that went without: the
            // fallback path clones the whole buffer — the `Arc` always has a
            // second holder, so it is never the cheap branch — and then hashes
            // every byte of it to name the image, on every repaint of every
            // visible bubble. Only while `data` really is the poster: once the
            // file arrives those bytes are the MP4, which has no still in it.
            let decoded_image = msg.media.as_ref().and_then(|m| {
                let cacheable = match m.media_type {
                    MediaType::Sticker | MediaType::Image => true,
                    MediaType::Video => m.data_is_preview,
                    _ => false,
                };
                (cacheable && !m.data.is_empty())
                    .then(|| app.get_decoded_image(message_id, m, cx))
                    .flatten()
            });
            // Progress belongs to the one clip that is loaded; a second voice
            // note in the same conversation must not borrow its position.
            let audio = (app.audio_owner() == Some(message_id.as_str())).then(|| AudioProgress {
                fraction: app.audio_progress(),
                elapsed_secs: app.audio_elapsed_secs(),
                total_secs: app.audio_total_secs(),
            });
            let is_pinned = |id: &str| {
                app.selected_chat_data().is_some_and(|chat| {
                    chat.pinned_messages.iter().any(|(pinned, _, expires)| {
                        pinned == id && *expires > wacore::time::now_millis()
                    })
                })
            };
            let is_selected = |id: &str| {
                app.message_selection()
                    .iter()
                    .any(|(chat, picked)| chat == chat_jid && picked == id)
            };
            let photos = || album.iter().filter_map(|ix| messages.get(*ix));
            let is_file = |message: &velo_core::ChatMessage| {
                message.media.as_ref().is_some_and(files::is_page)
                    && !crate::labs::hidden_by_delete(message)
            };
            let pointed_out_at = |id: &str| {
                app.pointed_out
                    .as_ref()
                    .filter(|(chat, pointed, _)| chat == chat_jid.as_ref() && pointed == id)
                    .map(|(_, _, at)| *at)
            };
            // Each file is drawn from its own message, alone or in a block.
            let mut file_faces = Vec::new();
            let file_tiles: Vec<FileTile> = if is_file(msg) {
                std::iter::once(msg)
                    .chain(photos().skip(1))
                    .map(|file| {
                        let faces = app.reaction_faces(chat_jid, file);
                        file_faces.extend(app.unasked_reactors(&faces));
                        FileTile {
                            page: app.page_picture(file),
                            transfer: app.file_transfer(chat_jid, &file.id, cx),
                            saved: app.saved_document_path(&file.id).is_some(),
                            pinned: is_pinned(&file.id),
                            selected: is_selected(&file.id),
                            faces,
                            stickers: app.reaction_sticker_images(file, cx),
                            // A row of one is marked as a whole.
                            pointed_out: (!album.is_empty())
                                .then(|| pointed_out_at(&file.id))
                                .flatten(),
                            message: Arc::clone(file),
                        }
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let reaction_faces = app.reaction_faces(chat_jid, msg);
            let unasked = app.unasked_reactors(&reaction_faces);
            let poll_unasked = app.poll_unasked(chat_jid, msg);
            let mut unasked_stickers = app.unasked_reaction_stickers(msg);
            for file in file_tiles.iter().skip(1) {
                unasked_stickers.extend(app.unasked_reaction_stickers(&file.message));
            }
            let props = BubbleProps {
                // How a channel's posts come by their ids is not known.
                sender_device: (!chat_jid.ends_with("@newsletter"))
                    // Under a block of files stands what the last one says.
                    .then(|| {
                        let last = if file_tiles.is_empty() {
                            None
                        } else {
                            photos().next_back()
                        };
                        crate::labs::sender_device_shown(last.unwrap_or(msg))
                    })
                    .flatten(),
                reaction_at: app.reaction_arrivals.start(chat_jid, message_id),
                pinned: is_pinned(message_id),
                card_image: app.card_image(msg),
                link_picture: msg
                    .link_preview
                    .as_ref()
                    .and_then(|preview| app.link_picture(preview)),
                album: (!album.is_empty() && file_tiles.is_empty()).then(|| {
                    Album(
                        photos()
                            .map(|photo| AlbumTile {
                                message: Arc::clone(photo),
                                decoded_image: photo
                                    .media
                                    .as_ref()
                                    .filter(|media| !media.data.is_empty())
                                    .and_then(|media| app.get_decoded_image(&photo.id, media, cx)),
                                is_downloading: app.is_downloading(&photo.id)
                                    || app.is_document_downloading(&photo.id),
                                saved: app.saved_document_path(&photo.id).is_some(),
                                pinned: is_pinned(&photo.id),
                                selected: is_selected(&photo.id),
                            })
                            .collect(),
                    )
                }),
                files: file_tiles,
                ids: ids.clone(),
                text: text.clone(),
                message: Arc::clone(msg),
                chat_jid: chat_jid.clone(),
                selection_order: *ix as u64,
                poll_marks: app.poll_marks(chat_jid, msg),
                announcements,
                playing_message_id: app.playing_message_id().map(|s| s.to_string()),
                is_group,
                is_own_number,
                quoted_group: msg
                    .quoted
                    .as_ref()
                    .and_then(|quote| quote.from_chat.as_deref())
                    .filter(|group| *group != chat_jid.as_str())
                    .and_then(|group| app.find_chat(group))
                    .map(|chat| chat.name.clone().into()),
                quoted_sender_is_self: msg
                    .quoted
                    .as_ref()
                    .is_some_and(|quote| quote.sender == "Me" || app.is_own_number(&quote.sender)),
                starts_run: *starts_run,
                picture_place,
                in_sight: std::rc::Rc::clone(&app.timeline_in_sight),
                meets_above: *meets_above,
                meets_below: *meets_below,
                video_poster: app.video_poster(message_id),
                decoded_image,
                audio,
                playback_speed: app.playback_speed(),
                transcript: app.transcript(chat_jid, message_id).cloned(),
                is_downloading: app.is_downloading(message_id)
                    || app.is_document_downloading(message_id),
                saved_document_path: app.saved_document_path(message_id),
                reaction_picker_for: app
                    .reaction_picker_for()
                    .filter(|id| *id == message_id.as_str() || photos().any(|p| p.id == *id))
                    .map(str::to_owned),
                reaction_picker_full: app.reaction_picker_full(),
                reaction_picker_query: app.reaction_picker_query().to_string(),
                reaction_picker_search: app.reaction_picker_search(),
                reaction_picker_stickers: app.reaction_picker_stickers(),
                posting_blocked: app
                    .group_members(chat_jid)
                    .and_then(|roster| roster.posting_blocked),
                selecting: app
                    .message_selection()
                    .first()
                    .is_some_and(|(chat, _)| chat == chat_jid),
                selected: if album.is_empty() {
                    is_selected(message_id)
                } else {
                    photos().all(|photo| is_selected(&photo.id))
                },
                is_preparing: app.is_audio_preparing(message_id),
                reaction_faces,
                reaction_stickers: app.reaction_sticker_images(msg, cx),
            };

            let bubble = render_message_bubble(props, entity.clone(), layout, cx);
            // A file's tile shows its own transfer. Only an upload that went
            // wrong has a line under it, to send again or to remove.
            let controls = if is_file(msg) {
                std::iter::once(msg)
                    .chain(photos().skip(1))
                    .filter(|file| app.file_transfer(chat_jid, &file.id, cx).is_none())
                    .find_map(|file| app.upload_controls(chat_jid, &file.id, entity.clone(), cx))
            } else {
                app.upload_controls(chat_jid, message_id, entity.clone(), cx)
                    .or_else(|| {
                        app.download_controls(chat_jid, message_id, entity.clone(), false, cx)
                    })
                    .or_else(|| {
                        photos().skip(1).find_map(|photo| {
                            app.download_controls(chat_jid, &photo.id, entity.clone(), false, cx)
                        })
                    })
            };
            let bubble = if let Some(controls) = controls {
                div()
                    .w_full()
                    .child(bubble)
                    .child(controls)
                    .into_any_element()
            } else {
                bubble.into_any_element()
            };
            let unasked: Vec<_> = unasked.into_iter().chain(file_faces).collect();
            if !unasked.is_empty() {
                let entity = entity.clone();
                // Deferred until the list releases its read of the app.
                cx.defer(move |cx| {
                    entity.update(cx, |app, _| app.demand_people(unasked));
                });
            }
            if poll_unasked {
                let entity = entity.clone();
                let (chat, id) = (chat_jid.clone(), msg.id.clone());
                cx.defer(move |cx| {
                    entity.update(cx, |app, cx| app.ask_earlier_votes(&chat, &id, cx));
                });
            }
            if !unasked_stickers.is_empty() {
                let entity = entity.clone();
                cx.defer(move |cx| {
                    entity.update(cx, |app, cx| {
                        app.want_reaction_stickers(unasked_stickers, cx);
                    });
                });
            }
            let app = entity.read(cx);
            let block_of_files = is_file(msg) && !album.is_empty();
            let pointed_out = app.pointed_out.as_ref().and_then(|(chat, id, at)| {
                (chat == chat_jid.as_ref()
                    && !block_of_files
                    && (id == message_id || photos().any(|photo| photo.id == *id)))
                .then_some(*at)
            });
            let bubble = match pointed_out {
                Some(at) => div()
                    .relative()
                    .w_full()
                    .child(bubble)
                    .child(crate::motion::pointed_out(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(metrics.radius_lg())
                            .bg(cx.theme().primary.opacity(0.2))
                            .debug_selector(|| "pointed-out".into()),
                        gpui::ElementId::Name(format!("point-out-{message_id}").into()),
                        at,
                        cx.reduce_motion(),
                    ))
                    .into_any_element(),
                None => bubble.into_any_element(),
            };
            if !cx.reduce_motion()
                && let Some(at) = app.arrivals.start(chat_jid, message_id)
            {
                crate::motion::message_in(
                    div().w_full().child(bubble),
                    gpui::ElementId::Name(format!("arrive-{message_id}").into()),
                    at,
                    msg.is_from_me,
                    metrics.space_lg(),
                )
            } else {
                bubble.into_any_element()
            }
        }
    }
}

/// Start the downloads a message's media is due by being on screen.
fn request_media(
    msg: &velo_core::ChatMessage,
    chat_jid: &SharedString,
    entity: &Entity<WhatsAppApp>,
    cx: &mut App,
) {
    let message_id = &msg.id;
    // The media check comes first: `current` clones the settings, which
    // is too much for every text row of every frame.
    if let Some(media) = msg.media.as_ref()
        && !msg.is_from_me
        && !msg.revoked
        && chat_jid != velo_core::STATUS_BROADCAST_JID
        && let labs = crate::labs::current()
        && labs.auto_download.includes(&media.media_type)
        && !labs.is_hidden(chat_jid)
        && entity
            .read(cx)
            .needs_auto_download(chat_jid, msg, media, labs.auto_download)
    {
        let entity = entity.clone();
        let chat = chat_jid.to_string();
        let id = message_id.clone();
        cx.defer(move |cx| {
            entity.update(cx, |app, cx| {
                app.maybe_auto_download_message(chat, id, true, cx)
            });
        });
    }
    if let Some(picture) = entity.read(cx).unasked_link_picture(msg) {
        let entity = entity.clone();
        cx.defer(move |cx| entity.update(cx, |app, cx| app.want_link_picture(picture, cx)));
    }
    if crate::platform::channel_preview::AUTOMATIC
        && !entity.read(cx).awaiting_cached_media(chat_jid, msg)
        && chat_jid.ends_with("@newsletter")
        && msg.media.as_ref().is_some_and(|media| {
            media.media_type == MediaType::Image
                && (media.data_is_preview || media.data.is_empty())
                && media
                    .preview_downloadable
                    .as_ref()
                    .or(media.downloadable.as_ref())
                    .is_some_and(|d| d.is_channel_preview_candidate())
        })
    {
        let entity = entity.clone();
        let chat = chat_jid.to_string();
        let id = message_id.clone();
        // Defer until the list releases its read of the app entity.
        cx.defer(move |cx| entity.update(cx, |app, cx| app.improve_channel_preview(chat, id, cx)));
    }
}

/// Where this opening's unread messages begin.
fn render_unread_divider(count: u32, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    let label = if count == 1 {
        crate::tr!(OneUnreadMessage).to_string()
    } else {
        crate::tr!(unread_messages, count)
    };
    div()
        .debug_selector(|| "unread-divider".into())
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .py(metrics.space_md())
        .child(
            div()
                .px(metrics.space_lg())
                .py(metrics.space_xs())
                .rounded_full()
                .bg(cx.theme().primary.opacity(0.14))
                .border_1()
                .border_color(cx.theme().primary.opacity(0.28))
                .font_features(crate::components::parts::tabular())
                .text_size(metrics.text_micro())
                .text_color(cx.theme().primary)
                .map(|el| liquid_glass::glass_panel(el, Surface::Date, cx))
                .child(label),
        )
}

/// A day's heading, pinned into the flow as its own row.
fn render_date_divider(
    at: chrono::DateTime<chrono::Utc>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let subtle = parts::subtle(cx);

    div()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .py(metrics.space_lg())
        .child(
            div()
                .px(metrics.space_lg())
                .py(metrics.space_xs())
                .rounded_full()
                .bg(cx.theme().secondary)
                .border_1()
                .border_color(cx.theme().border)
                .font_features(crate::components::parts::tabular())
                .text_size(metrics.text_micro())
                .text_color(subtle)
                .map(|el| liquid_glass::glass_panel(el, Surface::Date, cx))
                .child(format_date_divider(&at)),
        )
}

/// The bubble at the foot of the timeline while somebody is writing: three
/// dots, or a microphone and moving bars for a voice note.
///
/// In a group it carries the avatars of whoever is typing, because "someone
/// is typing" in a busy group is not useful on its own. The words are not
/// drawn beside it: a pointer or a screen reader asks for them, and the chat's
/// header says them while this row is scrolled out of sight.
fn render_typing(
    summary: &TypingSummary,
    pictures: Vec<Option<String>>,
    is_group: bool,
    meets_above: bool,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let typists = summary.typists.clone();
    let overflow = summary.overflow();
    let label: SharedString = crate::i18n::Language::current()
        .typing(summary, is_group, false)
        .into();
    let recording = summary.kind == ComposingKind::Audio;
    // A single typist in a group gets their own colour on the bubble; a crowd
    // stays neutral, because no one hue would be honest.
    let ink = if is_group && summary.total == 1 {
        // Keyed on the JID, like every other colour derived from an identity:
        // a contact known by a push name in one place and a number in another
        // has to come out the same colour in both.
        cx.product()
            .speaker(typists.first().map(|t| t.jid.as_str()).unwrap_or_default())
    } else {
        cx.theme().muted_foreground
    };
    let still = cx.reduce_motion() || !crate::motion::continuous(crate::motion::level());

    let row = div()
        .id("typing-row")
        .flex()
        .items_end()
        .gap(metrics.space_md())
        .role(gpui::Role::Image)
        .aria_label(label.clone())
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(label.clone()).build(window, cx)
        })
        .when(is_group, |el| {
            el.child(
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .children(typists.iter().enumerate().map(|(ix, typist)| {
                        div()
                            .debug_selector(move || format!("typing-picture-{ix}"))
                            // Overlapped on purpose: a stack reads as "these
                            // people", where a row reads as a list.
                            .when(ix > 0, |el| {
                                el.relative().ml(-metrics.space_lg()).child(
                                    // A ring around the one in front.
                                    div()
                                        .absolute()
                                        .inset(-metrics.space_xxs())
                                        .rounded_full()
                                        .bg(cx.theme().background),
                                )
                            })
                            .child(
                                Avatar::new(
                                    typist.jid.clone(),
                                    &typist.name,
                                    metrics.avatar_inline(),
                                )
                                .picture(pictures.get(ix).cloned().flatten(), None)
                                .on(cx.theme().background),
                            )
                    }))
                    .when(overflow > 0, |el| {
                        el.child(
                            div()
                                .ml(-metrics.space_lg())
                                .size(metrics.avatar_inline())
                                .rounded_full()
                                .bg(cx.theme().secondary)
                                .border_2()
                                .border_color(cx.theme().background)
                                .flex()
                                .items_center()
                                .justify_center()
                                .font_features(crate::components::parts::tabular())
                                .text_size(metrics.text_micro())
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("+{overflow}")),
                        )
                    }),
            )
        })
        .child(
            div()
                .debug_selector(|| "typing-bubble".into())
                .px(metrics.bubble_padding_x())
                .py(metrics.bubble_padding_y())
                .map(|el| {
                    let corners = bubble_corners(false, !meets_above, true, metrics);
                    let received = cx.product().hsla(cx.product().palette.message_received);
                    style_bubble_surface(rounded_corners(el, corners), received, false, false, cx)
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        // A line of a message, which is what it turns into.
                        .h((metrics.text_message() * MESSAGE_LEADING).round())
                        .map(|el| {
                            if recording {
                                el.gap(metrics.space_md())
                                    .child(
                                        gpui_component::Icon::from(ProductIcon::Mic)
                                            .size(metrics.icon_small())
                                            .text_color(ink),
                                    )
                                    .child(recording_bars(ink, still, metrics))
                            } else {
                                el.child(typing_dots(ink, still, metrics))
                            }
                        }),
                ),
        );
    // The row is as wide as the timeline, what answers the pointer is not.
    div()
        .w_full()
        .flex()
        .pt(if meets_above {
            metrics.bubble_gap_grouped()
        } else {
            metrics.bubble_gap_authored()
        })
        .child(row)
}

/// One turn of the dots and of the bars.
const TYPING_TURN: std::time::Duration = std::time::Duration::from_millis(1200);

fn typing_turn() -> gpui::Animation {
    gpui::Animation::new(TYPING_TURN)
        .repeat_synced()
        .with_max_fps(30.)
}

fn typing_dots(ink: gpui::Hsla, still: bool, metrics: Metrics) -> impl IntoElement + use<> {
    use gpui::AnimationExt as _;
    div()
        .flex()
        .items_center()
        .gap(metrics.space_xs() * 1.25)
        .children((0..3).map(move |i| {
            let dot = div().size(metrics.space_sm()).rounded_full().bg(ink);
            if still {
                return dot.into_any_element();
            }
            dot.relative()
                .with_animation(("typing-wave", i as usize), typing_turn(), move |dot, t| {
                    let lift = ((t - i as f32 * 0.12) * std::f32::consts::TAU)
                        .sin()
                        .max(0.);
                    dot.top(-metrics.space_xs() * lift)
                        .opacity(0.58 + 0.42 * lift)
                })
                .into_any_element()
        }))
}

/// How tall each bar gets, and where in the turn it starts.
const RECORDING_BARS: [(f32, f32); 7] = [
    (0.6, 0.08),
    (1.0, 0.52),
    (0.45, 0.25),
    (0.9, 0.71),
    (0.55, 0.38),
    (0.95, 0.83),
    (0.4, 0.17),
];

fn recording_bars(ink: gpui::Hsla, still: bool, metrics: Metrics) -> impl IntoElement + use<> {
    use gpui::AnimationExt as _;
    let tallest = metrics.icon_small() * 1.25;
    let width = metrics.space_xxs() * 1.5;
    div()
        .flex()
        .items_center()
        .h(tallest)
        .gap(metrics.space_xxs() * 1.5)
        .children(
            RECORDING_BARS
                .into_iter()
                .enumerate()
                .map(move |(i, (peak, start))| {
                    let bar = div().w(width).rounded_full().bg(ink);
                    if still {
                        return bar.h(tallest * peak).into_any_element();
                    }
                    bar.with_animation(("recording-bar", i), typing_turn(), move |bar, t| {
                        let swell = 0.5 - 0.5 * ((t + start) * std::f32::consts::TAU).cos();
                        bar.h(tallest * (0.25 + (peak - 0.25) * swell))
                    })
                    .into_any_element()
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone as _;

    #[test]
    fn the_floating_date_knows_its_own_heading() {
        let on = |day| {
            let mut message =
                velo_core::fixtures::message(&format!("day-{day}"), "a@example.invalid", "hi");
            message.timestamp = chrono::Local
                .with_ymd_and_hms(2026, 3, day, 12, 0, 0)
                .single()
                .expect("an unambiguous local time")
                .with_timezone(&chrono::Utc);
            message
        };
        // The encryption notice, then a heading and a message for each day.
        let cache = MessageListCache::new(&[on(13), on(14)], false, None);
        let heading = |top| sticky_date(&cache.items, top).map(|(ix, _)| ix);
        assert_eq!(heading(0), None);
        assert_eq!(heading(1), Some(1));
        assert_eq!(heading(2), Some(1));
        assert_eq!(heading(3), Some(3));
        assert_eq!(heading(cache.items.len()), Some(3), "at the end");
    }
}
