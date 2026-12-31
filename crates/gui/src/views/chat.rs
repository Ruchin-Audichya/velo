//! The connected view: sidebar, conversation, and whatever floats over them.

use crate::theme::liquid_glass;
use gpui::{
    AnyElement, App, AppContext, Axis, Context, DragMoveEvent, Entity, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled,
    Window, div, prelude::FluentBuilder as _,
};
use gpui_base::{HandleEdge, InteractiveElementExt as _, resize_handle};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Icon, IconName};

use crate::app::{Destination, MessageListCache, OfflineRecovery, WhatsAppApp};
use crate::components::{
    ChatListProps, EmptyState, InputAreaView, PluginContext, ProductIcon, StatusListProps,
    StatusSelection, StatusViewProps, ViewerProps, ViewerThumbnail, WaitingFiles, parts, plugin_ui,
    render_call_card, render_chat_backdrop, render_chat_header, render_chat_list,
    render_conversation_search, render_media_viewer, render_message_list, render_nav_rail,
    render_picture_view, render_status_list, render_status_view, render_waiting_files,
    waiting_height,
};
use crate::responsive::ResponsiveLayout;
use crate::theme::{Metrics, material};

use velo_core::{CallState, Chat};

struct ResizeSidebar;

impl Render for ResizeSidebar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub fn render_connected_view(
    app: &mut WhatsAppApp,
    calls: &CallState,
    window: &mut Window,
    cx: &mut Context<WhatsAppApp>,
) -> impl IntoElement + use<> {
    app.refresh_wrapped(cx);
    let wrapped = app.wrapped.open();
    app.ensure_file_drop(cx);
    app.ensure_input_area(window, cx);
    app.ensure_chat_search_input(window, cx);
    if app.destination() == Destination::Channels {
        app.ensure_channel_follow_input(window, cx);
        app.refresh_channels(cx);
    }
    // Before anything reads a plugin's tree: a field the plugin added this
    // frame needs somewhere to hold what is typed into it, and only the
    // render pass knows which widgets are on screen.
    app.sync_plugin_fields(window, cx);

    let layout = app.responsive_layout(window, cx);
    let fraction = app.rail_motion.sample(layout.rail_expanded(), window, cx);
    let layout = layout.with_rail_fraction(fraction);
    let votes = app.sample_poll_votes(!layout.can_show_details(), window, cx);
    let layout = if app.poll_votes_shown() {
        layout.with_details_fraction(votes)
    } else {
        // It has just gone, and the conversation has its room back.
        app.responsive_layout(window, cx)
            .with_rail_fraction(fraction)
    };
    let entity = cx.entity().clone();
    // Built here, where the app is still reachable: a header component takes
    // neither the app nor a `Context`, and drawing a plugin's widget needs
    // both. Owned elements, so nothing below is borrowing the app.
    let plugin_ctx = PluginContext {
        entity: entity.clone(),
        metrics: *layout.metrics(),
    };
    let mut plugin_actions = plugin_ui::slot(
        app.plugins(cx),
        velo_core::PluginSlot::ChatHeader,
        app,
        &plugin_ctx,
        cx,
    );
    let show_details_toggle = layout.can_show_details() && app.destination().has_conversations();
    if show_details_toggle {
        let entity = entity.clone();
        plugin_actions.push(
            Button::new("shared-files-toggle")
                .ghost()
                .icon(ProductIcon::FileText)
                .tooltip(crate::tr!(KeySharedFiles))
                .on_click(move |_, _, cx| {
                    entity.update(cx, |app, cx| {
                        app.shared_files_open = !app.shared_files_open;
                        if app.shared_files_open {
                            app.member_search = None;
                            app.group_panel = None;
                            app.contact_info_open = false;
                        }
                        cx.notify();
                    })
                })
                .into_any_element(),
        );
    }
    let selected_jid = app.selected_destination_jid();
    // On compact windows a details page replaces the conversation. Do not
    // mark covered messages as read or leave an invisible composer focused.
    let details = layout.show_chat_area()
        && app.destination().has_conversations()
        && selected_jid.as_deref().is_some_and(|jid| app.has_chat(jid));
    let info_open = details && app.contact_info_open;
    let files_open = details && !info_open && app.shared_files_open;
    let votes_open = details && !info_open && !files_open && app.poll_votes_shown();
    let compact_details = (info_open || files_open || votes_open) && !layout.can_show_details();
    // Cloned rather than borrowed: building the timeline's rows below needs
    // the app mutably, and these are handles — a clone is a refcount.
    let chat_list_scroll = app.chat_list_scroll().clone();
    let chat_list_focus = app.chat_list_focus().clone();
    let chat_search_input = app.chat_search_input(cx).cloned();
    let channel_follow = app.channel_follow_input().cloned();

    let message_list = app.message_list().clone();
    let away_from_latest = app.away_from_latest;
    let jump_count = app.jump_badge_count();
    let for_me_waiting = app.next_for_me().is_some();
    let input_area = app.input_area();
    // The composer draws itself into the slot the layout gave it, and only
    // this side knows what that is: left to its own defaults it used the
    // desktop height and icon size on a phone.
    if let Some(input) = &input_area {
        app.tell_message_box(cx);
        input.update(cx, |view, cx| {
            view.set_layout(layout.input_area_height(), layout.min_touch_target(), cx);
            view.set_waiting(app.arriving());
        });
    }
    // What this frame draws as the conversation, which is what decides
    // whether an arriving message has been seen. On a phone the chat list and
    // the conversation are the same slot, Status replaces both, and the
    // fullscreen viewer covers whatever is underneath it — a picture at the
    // size of the window is a mode, so the timeline behind it is no more
    // visible than a chat on another screen.
    let visible = (app.destination().has_conversations()
        && layout.show_chat_area()
        && !compact_details
        && !app.picture_showing()
        && app.media_viewer(cx).is_none())
    .then(|| selected_jid.clone())
    .flatten();
    app.note_visible_conversation(visible, window, cx);
    // Against what this frame is about to draw, and before anything reads the
    // chat list: a chat a complete load said was gone is kept only while it is
    // on screen, and this is where looking away is noticed.
    app.prune_departed_chats(cx);

    let viewer_focus = app.viewer_focus(cx).clone();
    let media = app.media_cache();

    let chat_list_cache = app.get_chat_list_cache(cx);
    let list_selected_jid = app.chat_list_selection_jid(&chat_list_cache);
    let list_props = ChatListProps {
        rows: app.chat_list_rows().clone(),
        wrapped_year: app.wrapped_year(),
        cache: chat_list_cache,
        destination: app.destination(),
        loading: app.chat_list_loading(cx),
        selected_jid: list_selected_jid,
        filter: app.chat_filter(),
        unread_count: app.unread_chat_count(),
        is_searching: app.is_searching(cx),
        search_input: chat_search_input.as_ref(),
        channel_follow: channel_follow.as_ref(),
        media: media.clone(),
        message_hits: if app.global_search.hits.is_empty() {
            Vec::new()
        } else {
            app.global_search.visible_hits(&crate::labs::current())
        },
        message_hits_loading: app.global_search.loading,
    };
    // A filter that matches none of the chats this window holds is not the
    // same as one that matches nothing: the rest of the list has not been
    // asked for yet, and the row that would answer a search — or the only
    // unread chat — can be on a page nobody has fetched. An empty list is at
    // its end by definition, so it asks like any other list that is; the
    // paging state is what stops it asking twice, and `Done` is what ends it.
    if app.destination().has_conversations() && (app.chat_list_is_empty(cx) || app.is_searching(cx))
    {
        app.want_more_chats(cx);
    }

    // The conversation is named rather than held, so nothing here borrows
    // `app` across the calls below that need it mutably. It used to be cloned
    // for exactly that, which meant copying every message in the conversation
    // once per frame for readers that only look at the timeline cache.
    let open_chat = selected_jid.clone().filter(|jid| app.has_chat(jid));
    let typing = open_chat.as_ref().and_then(|jid| app.typing_in(jid));
    let availability = open_chat
        .as_ref()
        .and_then(|jid| app.availability_of(jid))
        .cloned();
    let message_cache = open_chat
        .as_ref()
        .map(|jid| app.get_message_list_cache(jid, typing.clone(), layout));
    // A search hit picked before its chat's messages had loaded: the cache
    // just built is what the jump scrolls through, so this is the first
    // moment it can land.
    if message_cache.is_some() && app.global_search.pending_jump.is_some() {
        app.retry_pending_search_jump(cx);
    }
    // A call in a chat other than the one on screen is what the return banner
    // is for; a call in *this* chat is already obvious from the card.
    // Body observes state changes separately from video-frame notifications.
    // Reading the Calls entity here would make GPUI Fast invalidate the body
    // for every picture even when this banner has not changed.
    let banner = calls
        .active()
        .filter(|call| open_chat.as_deref().is_none_or(|jid| jid != call.peer_jid))
        .map(|call| (call.peer_name.clone(), call.elapsed_label()));
    // Rendered as an element here rather than passed down as state: the
    // search belongs to the conversation pane, and only this level has both
    // the app and the entity to drive it from.
    let search_bar = app.conversation_search(cx).map(|search| {
        crate::motion::fade_in(
            div().w_full().child(render_conversation_search(
                search,
                app.conversation_search_input(cx),
                entity.clone(),
                *layout.metrics(),
                cx,
            )),
            "conversation-search-in",
        )
        .into_any_element()
    });
    // The picture, when one is open. Above the conversation and below the
    // call card: a photo can wait, an incoming call cannot.
    let viewer = app.media_viewer(cx).and_then(|viewer| {
        let message = app.media_viewer_message(cx)?.clone();
        let media = message.media.as_ref()?;
        let image = (!media.data.is_empty() && !media.data_is_preview)
            .then(|| app.get_decoded_image(&message.id, media, cx))
            .flatten();
        // The thumbnail, drawn large while the full picture downloads.
        let preview = (image.is_none() && media.data_is_preview && !media.data.is_empty())
            .then(|| app.get_decoded_image(&message.id, media, cx))
            .flatten();
        let author = if message.is_from_me {
            SharedString::from(crate::tr!(You))
        } else {
            SharedString::from(app.author_label(open_chat.as_deref(), &message))
        };
        let is_loading = app.awaiting_cached_media(&viewer.jid, &message)
            || app.is_downloading(&message.id)
            || app.is_document_downloading(&message.id);
        Some(
            render_media_viewer(
                viewer,
                ViewerProps {
                    immersive: app.viewer_focus_mode.is_some(),
                    video: app.viewer_video_props(),
                    thumbnails: if app.viewer_focus_mode.is_none() && viewer.can_step() {
                        let start = viewer
                            .current
                            .saturating_sub(2)
                            .min(viewer.items.len().saturating_sub(5));
                        let nearby = &viewer.items[start..(start + 5).min(viewer.items.len())];
                        let mut next = nearby.iter().peekable();
                        let mut strip = Vec::new();
                        if let Some(chat) = app.find_chat(&viewer.jid) {
                            for msg in &chat.messages {
                                let Some(id) = next.peek() else {
                                    break;
                                };
                                if &msg.id != *id {
                                    continue;
                                }
                                next.next();
                                if msg.revoked || crate::labs::hidden_by_delete(msg) {
                                    continue;
                                }
                                let Some(media) = msg.media.as_ref() else {
                                    continue;
                                };
                                let is_video = media.media_type == velo_core::MediaType::Video;
                                // A video that has been fetched holds its file
                                // where the thumbnail was.
                                let picture = if is_video && !media.has_still_image() {
                                    app.video_poster(&msg.id).map(crate::video::video_image)
                                } else if media.data.is_empty() {
                                    None
                                } else {
                                    app.get_decoded_image(&msg.id, media, cx).map(|image| {
                                        if media.data_is_preview {
                                            image.preview_source(true)
                                        } else {
                                            image.tile_source(true)
                                        }
                                    })
                                };
                                strip.push(ViewerThumbnail {
                                    id: msg.id.clone(),
                                    picture,
                                    is_video,
                                });
                            }
                        }
                        strip
                    } else {
                        Vec::new()
                    },
                    message,
                    image,
                    preview,
                    is_loading,
                    author,
                },
                entity.clone(),
                &viewer_focus,
                *layout.metrics(),
                cx,
            )
            .into_any_element(),
        )
    });
    // Status, when that is where the window is. Resolved here for the same
    // reason the viewer is: the picture is the app's to decode, and this is
    // the level that still has it.
    let destination = app.destination();
    // Before the feed is read, because the reader is anchored to an update
    // and a rebuild can have moved it. Only where the reader is on screen:
    // the pane keeps its author while the window is elsewhere, and deriving
    // the feed for a frame that does not draw it is work for nothing. See
    // `reconcile_status_pane`.
    if destination == Destination::Status {
        app.ensure_status_page(cx);
        app.reconcile_status_pane(cx);
        app.ensure_status_reply(window, cx);
    }
    let status_feed = (destination == Destination::Status).then(|| app.status_feed());
    let status_view = status_feed.as_ref().and_then(|feed| {
        let selected = app.status_pane().author()?;
        let author = feed.author(selected)?;
        let at = app.status_pane().index_in(author.count());
        let message = feed.updates_of(author).nth(at)?.clone();
        // `and_then`, not `map`: a video update's bytes are its own MP4 once
        // it has been fetched, and there is no still in them to decode. The
        // frame below is what such an update draws.
        let image = message
            .media
            .as_ref()
            .filter(|media| !media.data.is_empty())
            .and_then(|media| app.get_decoded_image(&message.id, media, cx));
        let frame = app.video_current_frame(&message.id);
        // A video says it is loading in its *player*, not in the download
        // table: `start_video_download` records progress there and nowhere
        // else, so asking only the table left a video status reading "cannot
        // be shown here" for the whole download.
        let is_loading_update = image.is_none()
            && frame.is_none()
            && (app.is_downloading(&message.id)
                || app
                    .video_player_state(&message.id)
                    .is_some_and(|state| state.is_loading()));
        let liked = !app.own_reaction(&message).is_empty();
        Some(StatusViewProps {
            focus: app.status_focus.clone(),
            author_jid: author.jid.clone(),
            author_name: author.name.clone().into(),
            message,
            image,
            frame,
            index: at,
            count: author.count(),
            is_loading: is_loading_update,
            reply: app.status_reply_input(),
            liked,
        })
    });
    app.note_media_surface(cx);
    let status_list = status_feed.map(|feed| StatusListProps {
        pictures: feed
            .authors()
            .iter()
            .filter_map(|author| {
                let key = app.chat_named(&author.jid)?.avatar_cache_key.clone()?;
                Some((author.jid.clone(), key))
            })
            .collect(),
        feed,
        can_load_more: app.status_can_load_more(cx),
        selected: StatusSelection::of(app.status_pane().author()),
        scroll: app.status_list_scroll().clone(),
    });
    // Read-only: the user stopped waiting for a connection. The composer is
    // replaced rather than disabled in place, because the interesting part is
    // the way out, not the field.
    let offline_recovery = app.offline_recovery();
    let is_offline = offline_recovery.is_some();
    // "(You)" on the conversation with your own number, as on its list row.
    let is_own_number = open_chat
        .as_deref()
        .is_some_and(|jid| app.is_own_number(jid));
    let can_send = app.can_send();

    // Which surfaces this frame gives the keyboard somewhere to land. Only
    // the view drawing them can say: the composer outlives the conversation
    // that made it, the offline strip takes its place, and on a phone the
    // list and the conversation are one slot. See `sync_overlay_focus`.
    app.note_keyboard_surfaces(crate::app::KeyboardSurfaces {
        status_reader: destination == Destination::Status
            && status_view.is_some()
            && layout.show_chat_area()
            && !compact_details,
        chat_list: destination.has_conversations() && layout.show_sidebar(),
        composer: destination.has_conversations()
            && layout.show_chat_area()
            && open_chat.is_some()
            && !compact_details
            && !is_offline,
        viewer: viewer.is_some(),
        crop: destination.has_conversations()
            && layout.show_chat_area()
            && !compact_details
            && app.picture_view().is_some_and(|view| view.crop.is_some()),
        message_edit: false,
        message_delete: false,
        // The card floats above this view rather than inside it, so the root
        // is what knows whether one was drawn. See `WhatsAppApp::render`.
        call_card: false,
    });

    let rail = render_rail(app, entity.clone(), layout, cx);

    // Borrowed last, once nothing else needs `app` mutably: the header and
    // the empty state are the only readers of the chat itself, and everything
    // the timeline draws has already been gathered.
    let selected_chat = open_chat.as_deref().and_then(|jid| app.chat_named(jid));
    // Who is in it, where it is a group and the daemon has said. Asked for
    // when the conversation was opened; until the answer lands the header
    // draws the name alone, as it did before there was anything to draw.
    let members = open_chat.as_deref().and_then(|jid| app.group_members(jid));
    // Why the message box would only fail here, when the daemon has said.
    let composer_access = composer_access(open_chat.as_deref(), members);
    // The two panes, whichever destination they belong to.
    let show_list = layout.show_sidebar() && (!wrapped || !layout.is_mobile());
    let show_main = wrapped || (layout.show_chat_area() && !compact_details);
    let panes = div()
        .flex()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .when(
            !crate::theme::material::native_enabled(cx) && !liquid_glass::active(cx),
            |el| el.bg(material::ground(material::Area::Lists, cx, cx.theme().sidebar)),
        )
        .when(show_list, |el| {
            let sidebar = match status_list {
                Some(props) => {
                    render_status_list(props, entity.clone(), layout, cx).into_any_element()
                }
                None => render_chat_list(
                    list_props,
                    &chat_list_scroll,
                    &chat_list_focus,
                    entity.clone(),
                    layout,
                    cx,
                )
                .into_any_element(),
            };
            // Switching between Chats, Status, Channels and Communities slides
            // the new list up a few points as it fades in: a fifth of a
            // second, transform and opacity only, so it never costs a frame.
            let sidebar = crate::motion::rise_in(
                div()
                    .h_full()
                    .when(layout.is_mobile(), |el| el.w_full())
                    .child(sidebar),
                gpui::ElementId::Name(format!("pane-{}", destination.label()).into()),
                layout.metrics().space_md(),
            );
            el.child(
                div()
                    .relative()
                    .h_full()
                    .flex_shrink_0()
                    // The list asks for the whole width on a phone, so what
                    // holds it has to have that width.
                    .when(layout.is_mobile(), |el| el.w_full())
                    .child(sidebar)
                    .when(!layout.is_mobile(), |sidebar| {
                        let drag_entity = entity.clone();
                        let reset_entity = entity.clone();
                        let dragged_entity = entity.clone();
                        sidebar
                            .on_drag_move(
                                move |event: &DragMoveEvent<ResizeSidebar>, window, cx| {
                                    drag_entity.update(cx, |app, cx| {
                                        let layout = app.responsive_layout(window, cx);
                                        if !layout.is_mobile() {
                                            let from_edge = if gpui::right_to_left() {
                                                window.viewport_size().width
                                                    - event.event.position.x
                                            } else {
                                                event.event.position.x
                                            };
                                            let width = from_edge - layout.rail_width();
                                            let wanted = Some(layout.dragged_sidebar_rem(width));
                                            if app.sidebar_preference_rem != wanted {
                                                app.sidebar_preference_rem = wanted;
                                                cx.notify();
                                            }
                                        }
                                    });
                                },
                            )
                            .child(
                                resize_handle("chat-sidebar-divider", Axis::Horizontal)
                                    .inside(HandleEdge::Trailing)
                                    .with_appearance(std::rc::Rc::new(|handle,_,cx|{
                                        let accent=cx.theme().primary;
                                        let active=handle.is_active();
                                        Some(div().size_full().flex().items_center().justify_center()
                                            .child(div().flex_none().w(crate::theme::ActiveProductTheme::product(cx).metrics.space_xxs()).h(gpui::relative(0.10)).rounded_full().bg(accent).opacity(if active {1.} else {0.}).group_hover("handle",|s|s.opacity(0.7)))
                                            .into_any_element())
                                    }))
                                    .on_drag(ResizeSidebar, move |_, _, _, cx| {
                                        // Let go of when the drag ends, however it ends.
                                        let drag = cx.new(|_| ResizeSidebar);
                                        let app = dragged_entity.clone();
                                        cx.observe_release(&drag, move |_, cx| {
                                            let width = app.read(cx).sidebar_preference_rem;
                                            crate::theme::remember_chat_list_width(width, cx);
                                        })
                                        .detach();
                                        drag
                                    })
                                    .on_double_click(move |_, _, cx| {
                                        reset_entity.update(cx, |app, cx| {
                                            app.sidebar_preference_rem = None;
                                            crate::theme::remember_chat_list_width(None, cx);
                                            cx.notify();
                                        });
                                    }),
                            )
                    }),
            )
        })
        .when(show_main, |el| {
            if wrapped {
                el.child(app.wrapped.viewer(entity.clone()))
            } else if destination == Destination::Status {
                el.child(render_status_view(status_view, entity.clone(), layout, cx))
            } else if let Some(picture) = app.picture_view_props() {
                el.child(render_picture_view(picture, &entity, layout, cx))
            } else {
                el.child(render_chat_area(
                    ChatAreaProps {
                        selected_chat,
                        message_cache,
                        banner,
                        typing: typing.as_ref(),
                        availability: availability.as_ref(),
                        members,
                        channel_subscribers: selected_chat
                            .and_then(|chat| app.channel_info(&chat.jid))
                            .map(|info| info.subscriber_count),
                        search_bar,
                        input_area,
                        waiting: app.waiting_here(),
                        // Not greyed for the moment a switch takes.
                        can_send: can_send || app.arriving(),
                        composer_access,
                        offline_recovery,
                        is_own_number,
                        chosen_messages: selected_chat.map_or(0, |chat| {
                            app.message_selection()
                                .iter()
                                .filter(|(jid, _)| *jid == chat.jid)
                                .count()
                        }),
                        plugin_actions,
                        media: media.clone(),
                        away_from_latest,
                        jump_count,
                        for_me_waiting,
                        scheduled: {
                            let here = app.scheduled_here();
                            here.first().map(|first| (here.len(), first.at_ms))
                        },
                    },
                    &message_list,
                    entity.clone(),
                    layout,
                    cx,
                ))
            }
        });

    let details_frame = || {
        div()
            .flex()
            .h_full()
            .when(compact_details, |el| el.flex_1().min_w_0())
            .when(!compact_details, |el| {
                el.flex_shrink_0().w(layout.metrics().details_width())
            })
    };
    let panes = panes.when(info_open, |el| {
        el.children(selected_chat.map(|chat| {
            crate::motion::slide_in_right(
                details_frame().child(super::contact_info::render(
                    chat,
                    app.group_members(&chat.jid),
                    app.member_search.as_ref(),
                    app.group_panel.as_ref(),
                    app.loading_members(&chat.jid),
                    app.is_own_number(&chat.jid),
                    app.is_connected(),
                    app.known_phone(&chat.jid),
                    app.blocked.get(&chat.jid).copied().filter(|blocked| {
                        *blocked || crate::labs::tries(crate::labs::Trial::Block)
                    }),
                    app.channel_info(&chat.jid),
                    chat.messages
                        .iter()
                        .rev()
                        .filter(|m| !m.revoked)
                        .filter_map(|m| {
                            let media = m.media.as_ref()?;
                            if !matches!(
                                media.media_type,
                                velo_core::MediaType::Image | velo_core::MediaType::Video
                            ) || media.data.is_empty()
                            {
                                return None;
                            }
                            let image = app.get_decoded_image(&m.id, media, cx)?;
                            Some((m.id.clone(), image.source(false)))
                        })
                        .take(4)
                        .collect(),
                    entity.clone(),
                    media.clone(),
                    *layout.metrics(),
                    cx,
                )),
                "contact-info-in",
                layout.metrics().space_xxl(),
            )
        }))
    });
    let panes = panes.when(files_open, |el| {
        el.children(selected_chat.map(|chat| {
            // Slides in from the edge it lives on when opened.
            crate::motion::slide_in_right(
                details_frame().child(super::shared_files::render(
                    app,
                    chat,
                    app.shared_files_filter,
                    app.can_load_older_shared_files(&chat.jid, cx),
                    entity.clone(),
                    *layout.metrics(),
                    cx,
                )),
                "shared-files-in",
                layout.metrics().space_xxl(),
            )
        }))
    });

    let panes = panes.when(votes_open, |el| {
        el.children(crate::app::poll_votes::render_poll_votes(
            app,
            &entity,
            layout,
            compact_details,
            cx,
        ))
    });

    // A strip down the side where there is width for one, a bar across the
    // foot where there is not — and on a phone only while the list is on
    // screen, because a conversation there is the whole window.
    let shell = if layout.is_mobile() {
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(panes)
            .when(layout.show_sidebar(), |el| el.child(rail))
    } else {
        div().flex().size_full().child(rail).child(panes)
    };

    div().relative().size_full().child(shell).children(viewer)
}

/// The floating call card, for whichever screen the window is on.
///
/// Drawn by the root rather than by the conversation view, because a call is
/// not a thing about conversations: one arriving while Settings is open used
/// to ring at the far end with no card, no Accept and no Decline anywhere in
/// the window. It floats and takes no input of its own, so the screen
/// underneath stays usable for the whole call.
/// The navigation strip, with its unread counts and the account photo.
///
/// Its own function so the screens that replace the chat panes — Calls,
/// Files — keep it: a full-window screen with no way back but a text link
/// is a dead end, which the desktop messengers never are.
pub fn render_rail(
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    layout: crate::responsive::ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let screen = if app.calls_open {
        Some(crate::components::RailScreen::Calls)
    } else if app.files_open {
        Some(crate::components::RailScreen::Files)
    } else {
        None
    };
    render_nav_rail(
        app.destination(),
        screen,
        [
            app.unread_chat_count(),
            app.status_unseen(),
            app.unread_destination_count(Destination::Channels),
            app.unread_destination_count(Destination::Communities),
        ],
        app.account_summary(),
        app.switchable_accounts(),
        app.can_show_all_accounts()
            .then(|| app.showing_all_accounts()),
        app.may_add_account().then(|| app.adding_account()),
        &app.update,
        entity,
        layout,
        cx,
    )
}

pub fn render_call_overlay(
    app: &mut WhatsAppApp,
    window: &mut Window,
    cx: &mut Context<WhatsAppApp>,
) -> Option<AnyElement> {
    let layout = app.responsive_layout(window, cx);
    let call_focus = app.call_focus().clone();
    render_call_card(
        app.call_state(cx),
        app.call_card(cx),
        cx.entity().clone(),
        &call_focus,
        layout,
        app,
        cx,
    )
}

/// What the composer's slot shows in the open conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComposerAccess {
    /// Ordinary conversation: show the composer.
    Open,
    /// A group or channel whose posting permission has not been confirmed.
    Checking,
    /// A group or channel where this account may not post.
    Blocked(velo_core::PostingBlock),
}

/// Decide whether the composer belongs in this conversation.
///
/// Groups and channels stay closed until the daemon confirms permission, so a
/// cached roster or a failed lookup cannot show a message box that only fails
/// on send. Direct chats are not restricted and never wait on a roster.
fn composer_access(jid: Option<&str>, roster: Option<&velo_core::GroupRoster>) -> ComposerAccess {
    let Some(jid) = jid else {
        return ComposerAccess::Open;
    };
    let restricted = jid.contains("@g.us") || jid.contains("@newsletter");
    if !restricted {
        return ComposerAccess::Open;
    }
    match roster {
        Some(roster) => match roster.posting_blocked {
            Some(block) => ComposerAccess::Blocked(block),
            None if roster.posting_known => ComposerAccess::Open,
            None => ComposerAccess::Checking,
        },
        None => ComposerAccess::Checking,
    }
}

/// Everything the conversation pane draws, gathered by the caller so this
/// stays a function of one frame's state.
struct ChatAreaProps<'a> {
    selected_chat: Option<&'a Chat>,
    message_cache: Option<MessageListCache>,
    banner: Option<(String, String)>,
    typing: Option<&'a velo_core::TypingSummary>,
    availability: Option<&'a velo_core::Availability>,
    /// Who is in the open conversation, when it is a group the daemon has
    /// answered for.
    members: Option<&'a velo_core::GroupRoster>,
    /// Subscriber count for a channel, once the daemon has answered.
    channel_subscribers: Option<u64>,
    search_bar: Option<gpui::AnyElement>,
    input_area: Option<Entity<InputAreaView>>,
    /// Files waiting to be sent from here.
    waiting: Option<&'a WaitingFiles>,
    /// How many messages are scheduled here, and when the next one goes.
    scheduled: Option<(usize, i64)>,
    /// Whether anything can be sent from here at all.
    can_send: bool,
    /// Whether the message box belongs here, and why not when it does not.
    composer_access: ComposerAccess,
    offline_recovery: Option<OfflineRecovery>,
    /// Whether the open conversation is with this account's own number.
    is_own_number: bool,
    /// How many of its messages are chosen. Above none, the header gives its
    /// place to what can be done with them.
    chosen_messages: usize,
    /// What plugins want in the conversation's header, already rendered.
    ///
    /// Built here rather than inside the header, because drawing a widget
    /// needs the app and the header component takes neither it nor a
    /// `Context`. Empty when no plugin drew there, which is the ordinary
    /// case.
    plugin_actions: Vec<gpui::AnyElement>,
    media: Option<std::sync::Arc<dyn crate::session::MediaCache>>,
    /// Scrolled up from the newest message: show the jump-back button.
    away_from_latest: bool,
    /// New or unread messages waiting below the fold.
    jump_count: u32,
    /// A message for this account the reader has not been taken to.
    for_me_waiting: bool,
}

/// The round "@" over the jump-to-latest button, in its shape: takes the
/// reader to each unread message that tags or answers them, oldest first.
fn render_for_me_button(
    entity: Entity<WhatsAppApp>,
    overlap: gpui::Pixels,
    metrics: Metrics,
) -> impl IntoElement + use<> {
    let side = metrics.icon_button() * 1.15;
    div()
        .absolute()
        .right(metrics.space_xl())
        .bottom(metrics.space_lg() + overlap + side + metrics.space_lg())
        .child(crate::motion::pop_in(
            div().child(
                Button::new("jump-to-next-for-me")
                    .icon(Icon::new(ProductIcon::At))
                    .tooltip(crate::tr!(JumpToNextForMe))
                    .rounded_full()
                    .size(side)
                    .shadow_md()
                    .on_click(move |_, _, cx| {
                        entity.update(cx, |app, cx| app.jump_to_next_for_me(cx));
                    }),
            ),
            "jump-to-next-for-me-in",
        ))
}

fn render_chat_area(
    props: ChatAreaProps<'_>,
    message_list: &gpui::ListState,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let ChatAreaProps {
        selected_chat,
        message_cache,
        banner,
        typing,
        availability,
        members,
        channel_subscribers,
        search_bar,
        input_area,
        waiting,
        can_send,
        composer_access,
        offline_recovery,
        is_own_number,
        chosen_messages,
        plugin_actions,
        away_from_latest,
        jump_count,
        for_me_waiting,
        media,
        scheduled,
    } = props;
    let metrics = *layout.metrics();
    let awaiting = selected_chat
        .as_ref()
        .is_some_and(|chat| chat.messages.is_empty() && chat.newest.is_some());
    let base = if layout.is_mobile() {
        div().w_full()
    } else {
        div().flex_1().min_w_0()
    };

    base.flex()
        .flex_col()
        .h_full()
        .when(
            !crate::theme::material::native_enabled(cx) && !liquid_glass::active(cx),
            |el| {
                el.bg(material::ground(
                    material::Area::Conversation,
                    cx,
                    cx.theme().background,
                ))
            },
        )
        .map(|el| match selected_chat {
            // Centred by the same container the startup screens use, which
            // is also the one that does not clip what it centres: an empty
            // state is short, but not shorter than a pane on a handheld.
            None => el.child(crate::motion::fade_in(
                div().relative().size_full().child(
                    super::centered_view("empty-conversation", metrics.space_xxxl())
                        .surface(if liquid_glass::active(cx) {
                            cx.theme().background.opacity(0.85)
                        } else {
                            material::ground(material::Area::Page, cx, cx.theme().background)
                        })
                        .child(
                            EmptyState::new(crate::tr!(PickAConversation))
                                .artwork(crate::components::Artwork::Engine)
                                .description(crate::tr!(
                                    ChooseAChatOnTheLeftOrSearchForOneByNameOrMessage
                                ))
                                .shortcut(
                                    if cfg!(target_os = "macos") {
                                        "⌘K"
                                    } else {
                                        "Ctrl K"
                                    },
                                    crate::tr!(Search),
                                )
                                .shortcut("↑ ↓", crate::tr!(MoveBetweenChats)),
                        )
                        .child(render_start_actions(metrics)),
                )
                .child(crate::winter::layer("snow-start", cx))
                .child(crate::winter::drift("snow-drift", cx)),
                "empty-conversation-in",
            )),
            Some(chat) => {
                let is_group = chat.is_group;
                // Only overlap the base row. A multiline field, reply or emoji
                // tray still takes its extra height from the timeline.
                let floating = input_area.is_some()
                    && offline_recovery.is_none()
                    && composer_access == ComposerAccess::Open;
                let overlap = if floating && scheduled.is_none() && message_cache.is_some() {
                    layout.input_area_height() + metrics.space_sm()
                } else {
                    gpui::Pixels::default()
                };
                // The conversation goes on behind the waiting files as well.
                let box_overlap = overlap;
                let waiting_height = waiting.map_or(gpui::Pixels::ZERO, |waiting| {
                    waiting_height(waiting, can_send, layout)
                });
                let overlap = overlap + waiting_height;
                el.child(if chosen_messages > 0 {
                    crate::app::message_actions::render_selection_header(
                        entity.clone(),
                        chosen_messages,
                        layout,
                        cx,
                    )
                    .into_any_element()
                } else {
                    render_chat_header(
                        chat,
                        crate::components::typing_for_header(
                            typing,
                            availability,
                            chat.is_group,
                            away_from_latest,
                        ),
                        availability,
                        members,
                        channel_subscribers,
                        is_own_number,
                        can_send,
                        entity.clone(),
                        plugin_actions,
                        layout,
                        media,
                        cx,
                    )
                    .into_any_element()
                })
                .when(
                    chat.pinned_messages
                        .iter()
                        .any(|(_, _, expiry)| *expiry > wacore::time::now_millis()),
                    |el| {
                        let now = wacore::time::now_millis();
                        el.child(
                            div()
                                .id("pinned-messages")
                                .w_full()
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .max_h(metrics.space_xxxl() * 4.0)
                                .overflow_y_scroll()
                                .children(
                                    chat.pinned_messages
                                        .iter()
                                        .filter(|(_, _, expiry)| *expiry > now)
                                        .map(|(id, preview, _)| {
                                            let entity = entity.clone();
                                            let jid = chat.jid.clone();
                                            let id = id.clone();
                                            Button::new(SharedString::from(format!("pinned-{id}")))
                                                .ghost()
                                                .w_full()
                                                .icon(Icon::new(ProductIcon::Pin))
                                                .label(crate::tr!(pinned_line, preview))
                                                .on_click(move |_, _, cx| {
                                                    entity.update(cx, |app, cx| {
                                                        app.reveal_pinned_message(&jid, &id, cx)
                                                    });
                                                })
                                        }),
                                ),
                        )
                    },
                )
                .children(search_bar)
                .children(banner.map(|(name, elapsed)| {
                    render_return_banner(name, elapsed, entity.clone(), metrics, cx)
                }))
                // One sheet of wallpaper under the timeline and the message
                // box, whatever height the box has grown to.
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .relative()
                        .flex()
                        .flex_col()
                        .when_some(message_cache.as_ref(), |el, cache| {
                            el.child(render_chat_backdrop(cache.items.is_empty() && !awaiting, cx))
                                .child(crate::winter::layer("snow-chat", cx))
                        })
                        .children(message_cache.map(|cache| {
                            // Keep row state scoped to this chat, but paint the cached
                            // timeline in full on the first frame, even on rapid switches.
                            let jump_entity = entity.clone();
                            let for_me_entity = entity.clone();
                            div()
                                .id(SharedString::from(format!("chat-in-{}", chat.jid)))
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .relative()
                                .child(render_message_list(
                                    cache,
                                    message_list,
                                    entity.clone(),
                                    SharedString::from(chat.jid.clone()),
                                    is_group,
                                    crate::app::thread_replies::is_announcements(chat),
                                    is_own_number,
                                    awaiting,
                                    layout,
                                    overlap,
                                    cx,
                                ))
                                // Scrolled up: a round button back to the newest
                                // message. It stands in the gutter beside the
                                // bubbles, so it covers neither the ticks nor
                                // the reactions of the messages it floats over.
                                .when(away_from_latest, |el| {
                                    let jump_tip = if jump_count > 0 {
                                        crate::tr!(jump_new_messages, jump_count)
                                    } else {
                                        crate::tr!(JumpToLatest).to_string()
                                    };
                                    el.child(
                                        div()
                                            .absolute()
                                            .right(metrics.space_xs())
                                            .bottom(metrics.space_lg() + overlap)
                                            .child(crate::motion::pop_in(
                                                div()
                                                    .relative()
                                                    .debug_selector(|| "jump-to-latest".into())
                                                    .child(
                                                        gpui_component::button::Button::new(
                                                            "jump-to-latest",
                                                        )
                                                        .icon(gpui_component::IconName::ChevronDown)
                                                        .tooltip(jump_tip)
                                                        .rounded_full()
                                                        .size(metrics.icon_button())
                                                        .shadow_md()
                                                        .on_click(move |_, _, cx| {
                                                            jump_entity.update(cx, |app, cx| {
                                                                app.jump_to_latest(cx)
                                                            });
                                                        }),
                                                    )
                                                    .when(jump_count > 0, |el| {
                                                        el.child(
                                                            div()
                                                                .debug_selector(|| {
                                                                    "jump-to-latest-count".into()
                                                                })
                                                                .absolute()
                                                                .top(metrics.scaled(-4.))
                                                                .right(metrics.scaled(-4.))
                                                                .min_w(metrics.scaled(18.))
                                                                .h(metrics.scaled(18.))
                                                                .px(metrics.space_xs())
                                                                .rounded_full()
                                                                .bg(cx.theme().primary)
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .font_features(
                                                                    crate::components::parts::tabular(),
                                                                )
                                                                .text_size(metrics.text_micro())
                                                                .text_color(cx.theme().primary_foreground)
                                                                .child(if jump_count > 99 {
                                                                    "99+".to_string()
                                                                } else {
                                                                    jump_count.to_string()
                                                                }),
                                                        )
                                                    }),
                                                "jump-to-latest-in",
                                            )),
                                    )
                                })
                                .when(away_from_latest && for_me_waiting, |el| {
                                    el.child(render_for_me_button(
                                        for_me_entity,
                                        overlap,
                                        metrics,
                                    ))
                                })
                        }))
                        .children(waiting.map(|waiting| {
                            div()
                                .flex_shrink_0()
                                .mt(-overlap)
                                .mb(box_overlap)
                                .child(render_waiting_files(
                                    waiting, can_send, &entity, layout, cx,
                                ))
                        }))
                        .map(|el| {
                            if let Some(recovery) = offline_recovery {
                                el.child(render_offline_strip(entity.clone(), recovery, metrics, cx))
                            } else {
                                match composer_access {
                                    ComposerAccess::Blocked(block) => {
                                        el.child(render_posting_strip(block, metrics, cx))
                                    }
                                    ComposerAccess::Checking => {
                                        el.child(render_posting_checking_strip(metrics, cx))
                                    }
                                    ComposerAccess::Open => el
                                        .children(scheduled.map(|(count, next)| {
                                            // The strip is only a tint, and its
                                            // line is not read over artwork.
                                            div()
                                                .when(
                                                    !crate::theme::material::native_enabled(cx)
                                                        && !liquid_glass::active(cx),
                                                    |el| el.bg(cx.theme().background),
                                                )
                                                .child(
                                                    crate::app::scheduling::render_scheduled_strip(
                                                        count,
                                                        next,
                                                        entity.clone(),
                                                        cx,
                                                    ),
                                                )
                                        }))
                                        .children(input_area.map(|input| {
                                            if floating {
                                                div()
                                                    .flex_shrink_0()
                                                    .mx(metrics.space_md())
                                                    .mb(metrics.space_sm())
                                                    .mt(-box_overlap)
                                                    .relative()
                                                    .child(input)
                                                    .child(crate::winter::cap(
                                                        "snow-box",
                                                        metrics.composer_radius(),
                                                        cx,
                                                    ))
                                                    .into_any_element()
                                            } else {
                                                input.into_any_element()
                                            }
                                        })),
                                }
                            }
                        })
                )
                .on_drop({
                    let entity = entity.clone();
                    move |paths: &gpui::ExternalPaths, _window, cx| {
                        entity.update(cx, |app, cx| {
                            app.drop_paths(paths.paths().to_vec(), cx);
                        });
                    }
                })
            }
        })
}

/// Keep the first screen useful when a conversation is closed.
/// Dispatch the same actions as the keyboard bindings so focus is consistent.
fn render_start_actions(metrics: Metrics) -> impl IntoElement + use<> {
    let (new_key, commands_key) = if cfg!(target_os = "macos") {
        ("⌘N", "⇧⌘P")
    } else {
        ("Ctrl N", "Ctrl Shift P")
    };
    div()
        .mt(metrics.space_xl())
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(metrics.space_md())
        .child(
            Button::new("start-conversation")
                .primary()
                .icon(IconName::Plus)
                .label(crate::tr!(StartNewConversation))
                .accessibility_label(crate::tr!(StartNewConversation))
                .tooltip(new_key)
                .h(metrics.icon_button())
                .rounded(metrics.radius_md())
                .cursor_pointer()
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::app::forward::NewChat), cx)
                }),
        )
        .child(
            Button::new("start-commands")
                .label(crate::tr!(ShowCommands))
                .accessibility_label(crate::tr!(ShowCommands))
                .tooltip(commands_key)
                .h(metrics.icon_button())
                .rounded(metrics.radius_md())
                .cursor_pointer()
                .on_click(|_, window, cx| {
                    window.dispatch_action(
                        Box::new(crate::app::command_palette::OpenCommandPalette),
                        cx,
                    )
                }),
        )
}

/// What replaces the composer while the app is read-only.
///
/// Not a disabled field: a greyed-out composer says "you cannot type here"
/// and stops. What the reader needs is why, and the way back.
pub(crate) fn render_offline_strip(
    entity: Entity<WhatsAppApp>,
    recovery: OfflineRecovery,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let terminal = matches!(recovery, OfflineRecovery::PairAgain);
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(metrics.space_lg())
        .px(metrics.space_xl())
        .py(metrics.space_lg())
        .bg(cx.theme().secondary)
        .border_t_1()
        .border_color(cx.theme().border)
        .child(
            Icon::new(ProductIcon::WifiOff)
                .size(metrics.icon_small())
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(metrics.text_small())
                .text_color(cx.theme().muted_foreground)
                .child(if terminal {
                    crate::tr!(LoggedOutOnlyMessagesAndMediaStoredLocallyAreAvailable)
                } else {
                    crate::tr!(OfflineYourMessagesStayReadableReconnectToSend)
                }),
        )
        .child(
            Button::new("reconnect")
                .label(if terminal {
                    crate::tr!(SessionOptions)
                } else {
                    crate::tr!(Reconnect)
                })
                .ghost()
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    entity.update(cx, |app, cx| app.retry_whatsapp_connection(cx));
                }),
        )
}

/// What replaces the message box where this account may not post.
///
/// WhatsApp's own wording, centred where the box was. Not a disabled field:
/// typing into one that can only fail is what the "not sent, retry" bubbles
/// used to be.
fn render_posting_strip(
    block: velo_core::PostingBlock,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    use velo_core::PostingBlock;
    let line = match block {
        PostingBlock::AdminsOnly => crate::tr!(OnlyAdminsCanSendMessages),
        PostingBlock::NotMember => crate::tr!(NoLongerAGroupMember),
        PostingBlock::ChannelFollower => crate::tr!(OnlyChannelAdminsCanPost),
    };
    render_composer_notice("posting-blocked", line, metrics, cx)
}

/// What replaces the message box while posting permission is still unknown.
///
/// A neutral line rather than a block message: the answer may come back either
/// way, and until it does the composer stays out of a chat where sending may be
/// refused.
fn render_posting_checking_strip(metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    render_composer_notice(
        "posting-checking",
        crate::tr!(CheckingIfYouCanPostHere),
        metrics,
        cx,
    )
}

fn render_composer_notice(
    id: &'static str,
    line: &'static str,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .id(id)
        .flex_shrink_0()
        .flex()
        .justify_center()
        .px(metrics.space_xl())
        .py(metrics.space_lg())
        .bg(cx.theme().secondary)
        .border_t_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .text_size(metrics.text_small())
                .text_color(cx.theme().muted_foreground)
                .text_center()
                .child(SharedString::from(line)),
        )
}

/// "On call · 04:12 · Return to call", under the header of some other chat.
///
/// This is what makes the floating card safe to wander away from: the call is
/// still findable from wherever the user ends up.
fn render_return_banner(
    name: String,
    elapsed: String,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .flex()
        .items_center()
        .gap(metrics.space_lg())
        .px(metrics.space_xl())
        .py(metrics.space_md())
        .bg(cx.theme().primary.opacity(0.12))
        .when(liquid_glass::clear(cx), |el| {
            el.bg(crate::theme::material::panel(cx, cx.theme().sidebar))
        })
        .border_b_1()
        .border_color(cx.theme().primary.opacity(0.35))
        .child(
            Icon::new(ProductIcon::Phone)
                .size(metrics.icon_small())
                .text_color(cx.theme().primary),
        )
        .child(
            parts::one_line()
                .flex_1()
                .min_w_0()
                .text_size(metrics.text_small())
                .text_color(cx.theme().foreground)
                .child(crate::tr!(on_call_with, name)),
        )
        .child(
            div()
                .font_features(crate::components::parts::tabular())
                .text_size(metrics.text_meta())
                .text_color(cx.theme().primary)
                .child(elapsed),
        )
        .child(
            Button::new("return-to-call")
                .label(crate::tr!(ReturnToCall))
                .icon(Icon::new(IconName::ArrowRight))
                .ghost()
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    entity.update(cx, |app, cx| app.return_to_call(cx));
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use velo_core::{GroupRoster, PostingBlock};

    fn roster(
        jid: &str,
        posting_known: bool,
        posting_blocked: Option<PostingBlock>,
    ) -> GroupRoster {
        GroupRoster {
            jid: jid.to_string(),
            members: Vec::new(),
            posting_blocked,
            details: None,
            posting_known,
        }
    }

    #[test]
    fn direct_chats_never_wait_on_a_roster() {
        assert_eq!(
            composer_access(Some("559900000001@s.whatsapp.net"), None),
            ComposerAccess::Open
        );
        assert_eq!(
            composer_access(
                Some("559900000001@s.whatsapp.net"),
                Some(&roster("559900000001@s.whatsapp.net", false, None)),
            ),
            ComposerAccess::Open
        );
    }

    #[test]
    fn a_group_without_a_confirmed_roster_keeps_the_composer_out() {
        assert_eq!(
            composer_access(Some("120363000000000001@g.us"), None),
            ComposerAccess::Checking
        );
        assert_eq!(
            composer_access(
                Some("120363000000000001@g.us"),
                Some(&roster("120363000000000001@g.us", false, None)),
            ),
            ComposerAccess::Checking
        );
    }

    #[test]
    fn a_confirmed_open_group_gets_the_composer_back() {
        assert_eq!(
            composer_access(
                Some("120363000000000001@g.us"),
                Some(&roster("120363000000000001@g.us", true, None)),
            ),
            ComposerAccess::Open
        );
    }

    #[test]
    fn an_admins_only_group_blocks_a_non_admin() {
        assert_eq!(
            composer_access(
                Some("120363000000000001@g.us"),
                Some(&roster(
                    "120363000000000001@g.us",
                    true,
                    Some(PostingBlock::AdminsOnly),
                )),
            ),
            ComposerAccess::Blocked(PostingBlock::AdminsOnly)
        );
    }

    #[test]
    fn a_former_member_is_blocked_even_before_the_roster_is_confirmed() {
        assert_eq!(
            composer_access(
                Some("120363000000000001@g.us"),
                Some(&roster(
                    "120363000000000001@g.us",
                    false,
                    Some(PostingBlock::NotMember),
                )),
            ),
            ComposerAccess::Blocked(PostingBlock::NotMember)
        );
    }

    #[test]
    fn a_followed_channel_keeps_the_composer_out_until_its_role_is_known() {
        assert_eq!(
            composer_access(Some("120363000000000002@newsletter"), None),
            ComposerAccess::Checking
        );
        assert_eq!(
            composer_access(
                Some("120363000000000002@newsletter"),
                Some(&roster("120363000000000002@newsletter", false, None)),
            ),
            ComposerAccess::Checking
        );
        assert_eq!(
            composer_access(
                Some("120363000000000002@newsletter"),
                Some(&roster(
                    "120363000000000002@newsletter",
                    true,
                    Some(PostingBlock::ChannelFollower),
                )),
            ),
            ComposerAccess::Blocked(PostingBlock::ChannelFollower)
        );
    }

    #[test]
    fn a_channel_admin_gets_the_composer_back() {
        assert_eq!(
            composer_access(
                Some("120363000000000002@newsletter"),
                Some(&roster("120363000000000002@newsletter", true, None)),
            ),
            ComposerAccess::Open
        );
    }
}
