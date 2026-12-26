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
    AnyElement, App, Entity, InteractiveElement as _, IntoElement, ListAlignment, ListState,
    ParentElement, SharedString, Styled, div, list, prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::scroll::Scrollbar;

use crate::app::BubbleIds;
use crate::app::people::ask_for_people;
use crate::app::{MessageListCache, TimelineItem, WhatsAppApp};
use crate::components::message_bubble::render_encryption_notice;
use crate::components::message_bubble::{Album, AlbumTile, AudioProgress, BubbleProps};
use crate::components::parts;
use crate::components::{Avatar, BubbleText, EmptyState, ProductIcon, render_message_bubble};
use crate::responsive::ResponsiveLayout;
use crate::theme::{ActiveProductTheme as _, Metrics};
use crate::utils::format_date_divider;

use velo_core::{MediaType, TypingSummary};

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

/// The chat's wallpaper, as a layer under the timeline and the message box.
///
/// Both stand on one sheet of it: the box grows with a reply, a long draft or
/// the emoji tray, and what shows around it has to stay the conversation.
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
#[allow(clippy::too_many_arguments)]
pub fn render_message_list(
    cache: MessageListCache,
    state: &ListState,
    entity: Entity<WhatsAppApp>,
    chat_jid: SharedString,
    is_group: bool,
    is_own_number: bool,
    layout: ResponsiveLayout,
    underlap: gpui::Pixels,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();

    // What the list holds, not what the chat holds. In a conversation with no
    // history the other side may still be typing, and that row is the only
    // thing on screen with anything to say — drawn as an empty state instead,
    // the window said "No messages yet" over a live indicator, and the list
    // had already been synchronized to one row.
    if cache.items.is_empty() {
        return div()
            .flex_1()
            .min_h_0()
            .flex()
            .justify_center()
            .items_center()
            .p(metrics.space_xxxl())
            .relative()
            .child({
                let empty = EmptyState::new(crate::tr!(NoMessagesYet))
                    .icon(ProductIcon::MessageSquare)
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
    let media_hits = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let painted_media = std::rc::Rc::clone(&media_hits);
    let media_entity = entity.clone();
    let media_chat = chat_jid.clone();

    div()
        .flex_1()
        .min_h_0()
        .relative()
        .overflow_hidden()
        .on_children_prepainted(move |_, _, cx| {
            if !media_entity
                .read(cx)
                .media_cache()
                .is_some_and(|cache| cache.defers_message_media())
            {
                return;
            }
            let viewport = media_state.viewport_bounds();
            let mut visible: Vec<(usize, String)> =
                std::mem::take(&mut *painted_media.borrow_mut())
                    .into_iter()
                    .filter(
                        |(_, bounds): &((usize, String), gpui::Bounds<gpui::Pixels>)| {
                            bounds.bottom() > viewport.top()
                                && bounds.top() < viewport.bottom()
                                && bounds.right() > viewport.left()
                                && bounds.left() < viewport.right()
                        },
                    )
                    .map(|(id, _)| id)
                    .collect();
            visible.sort();
            visible.dedup();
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
        .child(
            // The gutter is each row's, not the list's. `gpui::list` honours
            // the vertical half of its own padding and lays every row out at
            // the left edge of its bounds regardless of the horizontal half,
            // so asking the list for `px` left the bubbles flush against the
            // window — and putting it on a container around the list moved
            // the *list* inwards instead, which is a different thing again:
            // the list's bounds are what its scrollbar paints itself over, so
            // a gutter there hung the scrollbar a gutter's width inside the
            // pane, floating over the conversation rather than at its edge.
            list(state.clone(), move |ix, _window, cx| {
                let media_ids: Vec<(usize, String)> = match items.get(ix) {
                    Some(TimelineItem::Message { ix, album, .. }) => std::iter::once(ix)
                        // An album names its first photo again.
                        .chain(album.iter().skip(1))
                        .filter_map(|ix| Some((*ix, messages.get(*ix)?)))
                        .filter(|(_, message)| {
                            entity.read(cx).has_deferred_media_reference(message)
                        })
                        .map(|(ix, message)| (ix, message.id.clone()))
                        .collect(),
                    _ => Vec::new(),
                };
                div()
                    .w_full()
                    .px(gutter)
                    .when(!media_ids.is_empty(), |element| {
                        let hits = std::rc::Rc::clone(&media_hits);
                        element.on_children_prepainted(move |bounds, _, _| {
                            if let Some(bounds) = bounds.first() {
                                hits.borrow_mut()
                                    .extend(media_ids.iter().map(|id| (id.clone(), *bounds)));
                            }
                        })
                    })
                    .child(render_row(
                        &items,
                        &messages,
                        &ids,
                        &text,
                        ix,
                        &entity,
                        &chat_jid,
                        is_group,
                        is_own_number,
                        layout,
                        metrics,
                        cx,
                    ))
                    .into_any_element()
            })
            .size_full()
            .pt(layout.conversation_gap())
            .pb(layout.conversation_gap() + underlap),
        )
        // A conversation scrolls as much as the sidebar does and said so with
        // nothing: how far back a reader is in a history that keeps growing
        // upwards as they page through it is exactly what a scrollbar is for.
        // The list's own state is the handle, because a self-measuring list is
        // the only thing that knows how tall its rows turned out.
        //
        // Left to itself the bar covers the bounds that handle reports, and the
        // list runs on behind a floating message box. So it takes this overlay's
        // instead, which ends where the box begins, and counts the hidden strip
        // out of the content too: the thumb still reaches both ends.
        .child(
            div()
                .absolute()
                .inset_0()
                .bottom(underlap)
                .debug_selector(|| "timeline-scrollbar".into())
                .child(
                    Scrollbar::vertical(state)
                        .viewport_from_layout()
                        .scroll_size(gpui::size(
                            state.viewport_bounds().size.width,
                            state.viewport_bounds().size.height
                                + state.max_offset_for_scrollbar().y
                                - underlap,
                        )),
                ),
        )
        .when(!cx.reduce_motion() && cache.items.len() > 8, |el| {
            el.when_some(sticky_date_label(&cache, state), |el, label| {
                el.child(
                    div()
                        .absolute()
                        .top(metrics.space_sm())
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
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
                                .text_color(parts::subtle(cx))
                                .map(|el| liquid_glass::glass_panel(el, Surface::Date, cx))
                                .child(label),
                        ),
                )
            })
        })
        .into_any_element()
}

fn sticky_date_label(cache: &MessageListCache, state: &gpui::ListState) -> Option<String> {
    let top = state.logical_scroll_top().item_ix;
    if top == 0 {
        return None;
    }
    let mut stamp = None;
    for item in cache.items.iter().take(top.saturating_add(1)) {
        match item {
            TimelineItem::DateDivider(at) => stamp = Some(*at),
            TimelineItem::Message { ix, .. } => {
                if let Some(message) = cache.messages.get(*ix) {
                    stamp = Some(message.timestamp);
                }
            }
            _ => {}
        }
    }
    stamp.map(|at| format_date_divider(&at))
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
    is_own_number: bool,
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
            render_typing(summary, pictures, is_group, metrics, cx).into_any_element()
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
            ends_run,
            album,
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

            // The rows that draw an avatar: see `render_message_bubble`.
            let shows_sender = is_group && *starts_run && !msg.is_from_me && msg.system.is_none();
            if shows_sender {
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
            let reaction_faces = app.reaction_faces(chat_jid, msg);
            let unasked = app.unasked_reactors(&reaction_faces);
            let props = BubbleProps {
                // How a channel's posts come by their ids is not known.
                sender_device: (!chat_jid.ends_with("@newsletter"))
                    .then(|| crate::labs::sender_device_shown(msg))
                    .flatten(),
                reaction_at: app.reaction_arrivals.start(chat_jid, message_id),
                pinned: is_pinned(message_id),
                card_image: app.card_image(msg),
                album: (!album.is_empty()).then(|| {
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
                ids: ids.clone(),
                text: text.clone(),
                message: Arc::clone(msg),
                chat_jid: chat_jid.clone(),
                selection_order: *ix as u64,
                poll_marks: app.poll_marks(chat_jid, msg),
                playing_message_id: app.playing_message_id().map(|s| s.to_string()),
                is_group,
                is_own_number,
                quoted_sender_is_self: msg
                    .quoted
                    .as_ref()
                    .is_some_and(|quote| quote.sender == "Me" || app.is_own_number(&quote.sender)),
                starts_run: *starts_run,
                sender_picture: shows_sender
                    .then(|| app.person_picture(&msg.sender))
                    .flatten(),
                ends_run: *ends_run,
                video_player_state: app.video_player_state(message_id),
                video_frame: app.video_current_frame(message_id),
                decoded_image,
                audio,
                playback_speed: app.playback_speed(),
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
            };

            let bubble = render_message_bubble(props, entity.clone(), layout, cx);
            let controls = app
                .upload_controls(chat_jid, message_id, entity.clone(), cx)
                .or_else(|| app.download_controls(chat_jid, message_id, entity.clone(), false, cx))
                .or_else(|| {
                    photos().skip(1).find_map(|photo| {
                        app.download_controls(chat_jid, &photo.id, entity.clone(), false, cx)
                    })
                });
            let bubble = if let Some(controls) = controls {
                div()
                    .w_full()
                    .child(bubble)
                    .child(controls)
                    .into_any_element()
            } else {
                bubble.into_any_element()
            };
            if !unasked.is_empty() {
                let entity = entity.clone();
                // Deferred until the list releases its read of the app.
                cx.defer(move |cx| {
                    entity.update(cx, |app, _| app.demand_people(unasked));
                });
            }
            let app = entity.read(cx);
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

/// The three dots at the foot of the timeline.
///
/// In a group it carries the avatars of whoever is typing, because "someone
/// is typing" in a busy group is not useful on its own.
fn render_typing(
    summary: &TypingSummary,
    pictures: Vec<Option<String>>,
    is_group: bool,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let typists = summary.typists.clone();
    let overflow = summary.overflow();
    let label = crate::i18n::Language::current().typing(summary, is_group, false);
    // A single typist in a group gets their own colour on the dots; a crowd
    // stays neutral, because no one hue would be honest.
    let dot_colour = if is_group && summary.total == 1 {
        // Keyed on the JID, like every other colour derived from an identity:
        // a contact known by a push name in one place and a number in another
        // has to come out the same colour in both.
        cx.product()
            .speaker(typists.first().map(|t| t.jid.as_str()).unwrap_or_default())
    } else {
        cx.theme().muted_foreground
    };
    let subtle = parts::subtle(cx);

    div()
        .w_full()
        .flex()
        .items_end()
        .gap(metrics.space_md())
        .py(metrics.space_sm())
        .when(is_group, |el| {
            el.child(
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .children(typists.iter().enumerate().map(|(ix, typist)| {
                        div()
                            // Overlapped on purpose: a stack reads as "these
                            // people", where a row reads as a list.
                            .when(ix > 0, |el| el.ml(-metrics.space_lg()))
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
                .flex()
                .flex_col()
                .gap(metrics.space_xs())
                .when(is_group, |el| {
                    el.child(
                        div()
                            .font_features(crate::components::parts::tabular())
                            .text_size(metrics.text_micro())
                            .text_color(subtle)
                            .when(
                                liquid_glass::clear(cx) || cx.product().wallpaper.image().is_some(),
                                |el| {
                                    el.bg(cx.theme().secondary)
                                        .rounded(metrics.radius_md())
                                        .px(metrics.space_sm())
                                },
                            )
                            .child(label),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics.space_xs())
                        .px(metrics.bubble_padding_x())
                        .py(metrics.bubble_padding_y())
                        .rounded(metrics.radius_lg())
                        .rounded_bl(metrics.radius_bubble_tail())
                        .bg(cx.product().hsla(cx.product().palette.message_received))
                        .children((0..3).map(move |i| {
                            use gpui::AnimationExt as _;
                            let dot = div().size(metrics.space_sm()).rounded_full().bg(dot_colour);
                            if cx.reduce_motion()
                                || !crate::motion::continuous(crate::motion::level())
                            {
                                return dot.into_any_element();
                            }
                            dot.relative()
                                .with_animation(
                                    ("typing-wave", i as usize),
                                    gpui::Animation::new(std::time::Duration::from_millis(1050))
                                        .repeat_synced()
                                        .with_max_fps(30.),
                                    move |dot, t| {
                                        let lift = ((t - i as f32 * 0.14) * std::f32::consts::TAU)
                                            .sin()
                                            .max(0.);
                                        dot.top(-metrics.space_xs() * lift)
                                            .opacity(0.58 + 0.42 * lift)
                                    },
                                )
                                .into_any_element()
                        })),
                ),
        )
}
