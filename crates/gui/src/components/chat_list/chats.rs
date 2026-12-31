//! The list of Chats: the pinned ones in a block, the others, and in a
//! search the messages found after them.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Entity, FocusHandle, FontWeight, IntoElement, ParentElement, SharedString,
    Styled, div, prelude::*,
};
use gpui_component::spinner::Spinner;
use gpui_component::{
    ActiveTheme as _, Sizable as _, VirtualListScrollHandle, scroll::Scrollbar, v_virtual_list,
};

use super::ChatListProps;
use super::model::{Item, ListModel};
use super::row::{Look, render_hit, render_row};
use crate::app::{WhatsAppApp, nearing_end};
use crate::responsive::ResponsiveLayout;
use crate::theme::Metrics;

pub(super) fn render_list(
    props: &ChatListProps<'_>,
    scroll_handle: &VirtualListScrollHandle,
    focus: &FocusHandle,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> AnyElement {
    let metrics = *layout.metrics();
    let model = ListModel::new(
        &props.cache.rows,
        props.is_searching,
        props.message_hits.len(),
        props.message_hits_loading,
    );
    if model.is_empty() {
        return if props.is_searching && !props.loading {
            no_matches(metrics, cx).into_any_element()
        } else {
            super::render_empty(props, entity, metrics, cx).into_any_element()
        };
    }

    let gap = metrics.space_md();
    // Beside the rows is the gap to the window with the chat, which is where
    // the scroll bar runs. On a phone there is no such window.
    let (rows_right, bar_right) = if layout.is_mobile() {
        (gap, gpui::Pixels::ZERO)
    } else {
        (gpui::Pixels::ZERO, -layout.frame_gap())
    };
    let bar_width = if layout.is_mobile() {
        gap
    } else {
        layout.frame_gap()
    };
    let thumb = cx.theme().muted_foreground.opacity(0.55);
    let thumb_width = metrics.scaled(4.);

    let rows = Arc::clone(&props.cache.rows);
    let hits: Rc<[_]> = props.message_hits.clone().into();
    let selected = props.selected_jid.clone();
    let media = props.media.clone();
    let hit_on = props.search.hit;
    let focus = focus.clone();
    let query: SharedString = if props.is_searching {
        props.search.query.clone()
    } else {
        SharedString::default()
    };

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .relative()
        .child(
            // The app is only updated for something new, see `ChatListRows`.
            v_virtual_list(
                props.rows.clone(),
                "chat-list",
                model.sizes(layout.sidebar_width(), metrics),
                move |_, on_screen, window, cx| {
                    let chats = model.chats_in(&on_screen);
                    // Near the end of what has been loaded, there had better
                    // be more behind it. The paging state prevents asking
                    // twice for one page.
                    if nearing_end(chats.end, rows.len()) && entity.read(cx).has_more_chats(cx) {
                        entity.update(cx, |app, cx| app.want_more_chats(cx));
                    }
                    // The list first has its first row built to measure it,
                    // which is not a look at the top of the list.
                    if on_screen != (0..1) {
                        if entity.read(cx).demands_new_avatars(&rows, &chats) {
                            entity.update(cx, |app, cx| {
                                app.demand_avatars_for_visible_range(&rows, chats.clone(), cx)
                            });
                        }
                        if entity.read(cx).wants_row_pictures(&rows, chats.clone()) {
                            entity.update(cx, |app, cx| app.want_row_pictures(&rows, chats, cx));
                        }
                    }
                    let keyboard = focus.is_focused(window) && window.last_input_was_keyboard();
                    let app = entity.read(cx);
                    on_screen
                        .filter_map(|index| {
                            let drawn = match model.item(index)? {
                                Item::ChatsHeading => {
                                    heading(crate::tr!(Chats), metrics, cx).into_any_element()
                                }
                                Item::MessagesHeading => {
                                    heading(crate::tr!(Messages), metrics, cx).into_any_element()
                                }
                                Item::Loading => div()
                                    .debug_selector(|| "chat-list-looking".into())
                                    .h(metrics.dense(44.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Spinner::new().small())
                                    .into_any_element(),
                                Item::Chat(at) => {
                                    let row = rows[at].clone();
                                    // The same person can be in the other
                                    // accounts too.
                                    let here = !row.is_elsewhere();
                                    let open =
                                        here && selected.as_deref() == Some(row.jid.as_str());
                                    let look = Look {
                                        shape: model.shape(at),
                                        in_block: model.in_block(at),
                                        open,
                                        ringed: keyboard && open && hit_on.is_none(),
                                        menu_open: here
                                            && app.chat_list_menu() == Some(row.jid.as_str()),
                                        query: query.clone(),
                                        picture: app.row_picture(&row),
                                    };
                                    render_row(row, look, entity.clone(), layout, media.clone(), cx)
                                }
                                Item::Hit(at) => {
                                    let hit = hits.get(at)?;
                                    let chat = app.chat_named(&hit.chat_jid);
                                    render_hit(
                                        hit,
                                        chat.is_some_and(|chat| chat.is_group),
                                        chat.and_then(|chat| chat.avatar_cache_key.clone()),
                                        &query,
                                        keyboard && hit_on == Some(at),
                                        entity.clone(),
                                        layout,
                                        media.clone(),
                                        cx,
                                    )
                                }
                            };
                            Some(div().pl(gap).pr(rows_right).child(drawn))
                        })
                        .collect()
                },
            )
            .track_scroll(scroll_handle)
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right(bar_right)
                .w(bar_width)
                .child(
                    Scrollbar::vertical(scroll_handle)
                        .viewport_from_layout()
                        .styles(move |styles| {
                            let inset = (bar_width - thumb_width) / 2.;
                            styles
                                .track(|track| track.width(bar_width))
                                .track_hover(|track| track.width(bar_width))
                                .track_active(|track| track.width(bar_width))
                                .thumb(|t| {
                                    t.bg(thumb).width(thumb_width).inset(inset).radius(inset)
                                })
                                .thumb_hover(|t| {
                                    t.bg(thumb).width(thumb_width).inset(inset).radius(inset)
                                })
                                .thumb_active(|t| {
                                    t.bg(thumb).width(thumb_width).inset(inset).radius(inset)
                                })
                        }),
                ),
        )
        .into_any_element()
}

fn heading(text: &'static str, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .debug_selector(move || format!("chat-list-heading-{text}"))
        .h(metrics.dense(28.))
        .pt(metrics.dense(4.))
        .pb(metrics.dense(6.))
        .pl(metrics.scaled(14.))
        .flex()
        .items_center()
        .text_size(metrics.scaled(13.))
        .font_weight(FontWeight(650.))
        .text_color(cx.theme().muted_foreground)
        .child(text)
}

fn no_matches(metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .debug_selector(|| "chat-list-no-matches".into())
        .flex_1()
        .w_full()
        .pt(metrics.scaled(60.))
        .text_center()
        .text_size(metrics.scaled(16.))
        .font_weight(FontWeight::BOLD)
        .text_color(cx.theme().foreground)
        .child(crate::tr!(NoMatches))
}
