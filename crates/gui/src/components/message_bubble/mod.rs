//! One message in the timeline.
//!
//! The time and its tick sit inline at the end of the last line rather than
//! on a row of their own, which is what lets a one-word message be a
//! one-word bubble. Nothing here predicts a height: the list measures each row
//! as it lays it out, so a padding changed in this file cannot drift out of
//! step with a number kept elsewhere.

mod album;
pub mod audio;
pub(crate) mod business;
pub(crate) mod cards;
pub(crate) mod files;
mod hover_icons;
mod keyboard_menu;
#[cfg(test)]
mod look_tests;
mod media;
mod poll;
mod quote;
mod reactions;
mod sender_device;
mod system;
mod transcript;

use crate::retained_image::RetainedImage;
use crate::theme::liquid_glass::{self, Surface};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Corners, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    RenderImage, SharedString, StatefulInteractiveElement as _, Styled, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Icon, IconName, Sizable as _, h_flex, v_flex};

pub use audio::SPEEDS;
pub(crate) use sender_device::sender_device_label;
pub use system::render_encryption_notice;

use album::render_album;
pub use album::{Album, AlbumTile};
pub use files::FileTile;
use hover_icons::{HoverIcons, Measured};
pub(crate) use hover_icons::{answers, gutter_width};
use media::{MediaProps, render_media_content};
pub(crate) use media::{decode_sticker, sticker_payload_is_valid};
pub(crate) use media::{format_bytes, is_pdf};
use poll::render_poll;
pub use poll::{POLL_FACES, PollFace, PollMarks};
use quote::{QuotePlace, render_quote};
pub(crate) use reactions::reaction_symbol;
pub use reactions::{reaction_pill_height, render_reaction_pill};
use reactions::{
    render_full_reaction_picker, render_hover_actions, render_reaction_picker,
    render_reactions_with_total,
};

use sender_device::render_sender_device;

use crate::app::message_menu::{Command, MenuEntry};
use crate::app::{
    BubbleIds, CopyMessage, DeleteMessage, DownloadMessage, EditMessage, OpenMessageLink,
    QuotePicture, ReplyToMessage, RetryMessage, SelectMessage, StickerPage, ToggleStarredMessage,
    WhatsAppApp, can_delete_sent,
};
use crate::components::run_pictures::{PicturePlace, picture_room};
use crate::components::{
    BubbleText, ProductIcon, bubble_status_ticks, picture_status_ticks, render_rich_text,
};
use crate::components::{emoji_only, parts};
use crate::responsive::ResponsiveLayout;
use crate::theme::{ActiveProductTheme as _, Metrics};
use crate::utils::format_time_local;
use velo_core::ChatMessage;

/// Everything one bubble needs, gathered by the list.
pub struct BubbleProps {
    pub reaction_at: Option<wacore::time::Instant>,
    /// This row's element ids, formatted when the timeline was built.
    pub ids: BubbleIds,
    /// This row's text, parsed when the timeline was built. Travels with the
    /// row for the same reason the ids do: deriving it here is deriving it
    /// per frame for text that cannot change without a rebuild.
    pub text: BubbleText,
    /// Shared with the timeline's cache rather than copied out of it: a
    /// `ChatMessage` is four `String`s, a reaction map, a quote and a media
    /// handle, and the list builds one of these per visible row per frame.
    pub message: Arc<ChatMessage>,
    /// Which conversation this row is drawn in. A bubble does not carry it
    /// — the vote names the chat, so it travels in beside the message.
    pub chat_jid: SharedString,
    /// Current message index used when text spans multiple bubbles.
    pub selection_order: u64,
    /// What a poll draws beyond the message. Empty on every other row.
    pub poll_marks: PollMarks,
    pub playing_message_id: Option<String>,
    pub is_group: bool,
    /// Whether the conversation is with your own number, which is what makes
    /// a sent message read the moment it lands.
    pub is_own_number: bool,
    /// A community's announcement group, whose posts stand in the middle and
    /// are replied to from under them.
    pub announcements: bool,
    /// Resolved while the list holds the app, so rendering never re-enters it.
    pub quoted_sender_is_self: bool,
    /// The group a private answer is about.
    pub quoted_group: Option<SharedString>,
    /// First message of a run by this author, which is what earns the sender
    /// name.
    pub starts_run: bool,
    /// Told where the row keeps room for the sender's picture, which
    /// `run_pictures` draws.
    pub picture_place: Option<PicturePlace>,
    /// Where the conversation is seen, once it was drawn.
    pub in_sight: Rc<Cell<Option<gpui::Bounds<Pixels>>>>,
    /// Whether the bubble meets another of its run above or below. There the
    /// gap is narrow and the corners are tight.
    pub meets_above: bool,
    pub meets_below: bool,
    /// A played video's first picture, once its file has taken the place of
    /// the thumbnail.
    pub video_poster: Option<Arc<RenderImage>>,
    pub decoded_image: Option<RetainedImage>,
    /// The picture a location or a link preview carried with it.
    pub card_image: Option<RetainedImage>,
    /// The larger picture of a link, where there is one.
    pub link_picture: Option<crate::app::link_pictures::LinkPicture>,
    /// The picture of the message this one answers.
    pub quote_image: Option<QuotePicture>,
    /// The photos this row draws together, when it draws more than one. This
    /// message is the first of them, and the row's own commands are its.
    pub album: Option<Album>,
    /// The files this row draws as pages, itself the first of them. Empty on
    /// every other row.
    pub files: Vec<FileTile>,
    /// Where this clip's playback is, when this clip is the one playing.
    ///
    /// Read out by the list rather than looked up here: the virtual list has
    /// already leased the app to build this row, and reading that entity a
    /// second time inside the row panics. Every value a bubble needs from the
    /// app comes through this struct for that reason.
    pub audio: Option<AudioProgress>,
    pub playback_speed: f32,
    /// The words of this voice message, when they were asked for.
    pub transcript: Option<crate::app::transcripts::Transcript>,
    /// Whether this message's media is being fetched right now.
    pub is_downloading: bool,
    /// Exact native file produced by this message's download, if still known.
    pub saved_document_path: Option<std::path::PathBuf>,
    /// The message the quick reactions or the full grid are open for: this
    /// one, or a photo in its album. Travels with the row for the reason the
    /// ids do: reading the app here would re-enter the entity the virtual
    /// list already leased to build it.
    pub reaction_picker_for: Option<String>,
    /// Whether that open picker is the full grid behind the menu pill's
    /// "+", with the search text and box it filters by.
    pub reaction_picker_full: bool,
    pub reaction_picker_query: String,
    pub reaction_picker_search: Option<Entity<gpui_component::input::InputState>>,
    /// The picker's sticker page, while that is the one showing.
    pub reaction_picker_stickers: Option<StickerPage>,
    /// Why this account may not write in this group or channel, if it may not.
    pub posting_blocked: Option<velo_core::PostingBlock>,
    /// Whether this window has pinned this message. Session memory, for
    /// the reason its home gives: the store has no pin column yet.
    pub pinned: bool,
    /// Whether select mode is open in this chat, and whether this message
    /// is one of the chosen. The check and the tint both read from here.
    pub selecting: bool,
    pub selected: bool,
    /// Whether its downloaded audio is being decoded or retimed for playback.
    pub is_preparing: bool,
    /// The pictures drawn beside each reaction, keyed by its emoji.
    pub reaction_faces: std::collections::HashMap<String, Vec<crate::app::reactors::ReactionFace>>,
    /// The stickers among the reactions that are here to be drawn.
    pub reaction_stickers: std::collections::HashMap<String, RetainedImage>,
    /// What it was sent from, when that is known and to be shown.
    pub sender_device: Option<velo_core::SenderDevice>,
}

/// How far into the voice note the player is.
#[derive(Debug, Clone, Copy)]
pub struct AudioProgress {
    pub total_secs: f32,
    /// 0..=1 through the clip.
    pub fraction: f32,
    pub elapsed_secs: f32,
}

pub fn render_message_bubble(
    props: BubbleProps,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let layout = if props.selecting {
        layout.with_selection_marks()
    } else {
        layout
    };
    let metrics = *layout.metrics();
    let ids = props.ids;
    let message = props.message;
    // A row nobody typed belongs to the conversation, not to a side of it.
    if let Some(notice) = &message.system {
        return div()
            .w_full()
            .flex()
            .justify_center()
            .pt(metrics.bubble_gap_authored())
            .child(system::render_system_row(
                notice,
                message.sender.clone(),
                message.id.clone(),
                entity,
                metrics,
                cx,
            ))
            .into_any_element();
    }
    let is_from_me = message.is_from_me;
    let message_id = message.id.clone();
    let bubble_id = ids.bubble.clone();
    let content = &props.text;
    let time: SharedString = format_time_local(&message.timestamp).into();
    let status = message.delivery_in(props.is_own_number);
    let edited = message.edited && !message.revoked;
    let is_playing = props.playing_message_id.as_deref() == Some(message_id.as_str());

    // A name if anyone has one, and the number if nobody does. The number is
    // drawn rather than stored: `sender_name` only ever gains a value, so a
    // row stamped with a number could never take the push name that arrives
    // after it, and everyone unknown would stay a number for the session.
    let sender_name: Option<SharedString> = (props.is_group && !is_from_me && props.starts_run)
        .then(|| SharedString::from(message.author_label().into_owned()));
    let has_sender_name = sender_name.is_some();
    let corners = bubble_corners(is_from_me, !props.meets_above, !props.meets_below, metrics);
    // Announcements stand in the middle, away from the pictures' column.
    let group_avatar = props.is_group && !is_from_me && !props.announcements;
    let layout = if group_avatar {
        layout.with_sender_avatar()
    } else {
        layout
    };
    let visible_media = message
        .media
        .as_ref()
        .filter(|_| !crate::labs::hidden_by_delete(&message));
    let replies = crate::app::thread_replies::button_count(
        props.announcements,
        crate::app::thread_replies::may_reply(),
        &message,
    )
    .filter(|_| !props.selecting);
    let only_emoji = content.is_only_emoji();
    let bare = only_emoji || is_lone_sticker(&message);
    // A photo or video sits in its bubble with one small inset on every side,
    // whatever else the message holds. Words around it keep the distance to
    // the bubble's edge they have in any other message.
    let words_over_picture = has_sender_name
        || message.quoted.is_some()
        || !message.forwarded.is_no()
        || message
            .business
            .as_ref()
            .is_some_and(|business| !business.header.is_empty());
    let words_under_picture = !content.is_empty() || message.business.is_some();
    let is_file = visible_media.is_some_and(files::is_page);
    // In an album each photo wears its own, and a file has them on its page.
    let has_reactions = !message.reactions.is_empty() && props.album.is_none() && !is_file;
    // Files in a block have a surface each, and nothing around them.
    let is_block = is_file && props.files.len() > 1;
    // A page reaches the edges of its bubble.
    let inset = if is_file {
        gpui::Pixels::ZERO
    } else {
        metrics.media_inset()
    };
    let picture_size = visible_media
        .filter(|media| {
            matches!(
                media.media_type,
                velo_core::MediaType::Image | velo_core::MediaType::Video
            )
        })
        .map(|media| match &props.album {
            Some(album) => album::album_size(album, &layout),
            None => media::picture_size(media, &layout, words_over_picture || words_under_picture),
        })
        .or_else(|| is_file.then(|| (f32::from(files::single_width(&layout)), 0.)));
    // What a link leads to is framed like a picture, with or without one.
    let link = cards::LinkCard::of(
        &message,
        props.link_picture.clone(),
        props.card_image.clone(),
        layout,
    )
    .filter(|_| message.media.is_none());
    let has_link = link.is_some();
    // Without own words the card is the message, and has the time in it.
    let link_alone = has_link && !words_under_picture;
    // It needs air above it where it has a picture or a ground of its own.
    let link_apart = link
        .as_ref()
        .is_some_and(|link| !link_alone || link.picture_on_top());
    let link_pointed: SharedString = format!("link-bubble-{message_id}").into();
    let has_picture = picture_size.is_some();
    let framed = has_picture || has_link;
    let frame_width = picture_size
        .map(|(width, _)| px(width))
        .or_else(|| link.as_ref().map(|link| link.width));
    let time_on_picture = has_picture && !is_file && !words_under_picture;
    // On a file without a caption it stands beside the size.
    let time_on_file = is_file && !words_under_picture;
    let words_x = metrics.bubble_padding_x() - inset;
    let words_y = metrics.bubble_padding_y() - inset;
    let words_only = message.quoted.is_none()
        && message.media.is_none()
        && message.business.is_none()
        && message.poll.is_none()
        && message.location.is_none()
        && !has_link;
    let can_double_click_reply = !props.selecting
        && !is_block
        && !crate::labs::hidden_by_delete(&message)
        && !props.chat_jid.ends_with("@newsletter")
        && props.posting_blocked.is_none();
    let double_click_reply_entity = entity.clone();
    let double_click_reply_id = message_id.clone();
    // The sender's own hue, so a group reads as a conversation between people
    // rather than a wall of one colour.
    let sender_hue = cx.product().speaker(&message.sender);

    let product = cx.product();
    let bubble_bg = if is_from_me {
        product.hsla(product.palette.message_sent)
    } else {
        product.hsla(product.palette.message_received)
    };

    let link_ink = if is_from_me {
        product.hsla(product.sent_link)
    } else {
        product.hsla(product.received_link)
    };

    let retry_entity = entity.clone();
    let retry_id = message_id.clone();
    let failed = message.is_failed();
    // Whether there is anything to send again — which is not the same
    // question as whether the send failed, and drawing the button off the
    // latter offered a retry that had nothing to put on the wire.
    let can_retry = message.resend().is_some();

    // Right-click anywhere on the row, which is what a desktop reader reaches
    // for and the only route to these commands that does not require finding a
    // control that is invisible until the pointer is already over it.
    let menu_id = message_id.clone();
    // A refcount, not a rescan: the row's text already parsed these when the
    // timeline was built, and the targets were shared then.
    let menu_links = content.link_targets().clone();
    let selecting = props.selecting;
    let menu_entity = entity.clone();
    let saved = props.saved_document_path.is_some();
    let menu_can_copy = can_copy(&message, saved);
    let answers = answers(&message, &props.chat_jid, props.posting_blocked);
    let menu_builder = menu_for(
        &message,
        &props.chat_jid,
        menu_links.clone(),
        saved,
        props.pinned,
        answers.reply,
        props.transcript.is_some(),
    );

    #[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
    if std::env::var_os("VELO_REVIEW_MENU").is_some()
        && message_id == crate::app::message_menu::review_message()
    {
        crate::app::message_menu::REVIEW_MENU
            .with_borrow_mut(|slot| *slot = Some(menu_builder.clone()));
    }

    // A finger has no hover: a phone keeps the bar with its three buttons.
    let on_phone = layout.is_mobile();
    let announcements = props.announcements;
    let gutter = || div().flex_shrink_0().w(gutter_width(metrics));
    let bubble_bounds = Rc::new(Cell::new(None));
    let measured = Rc::clone(&bubble_bounds);
    let menu_bounds = Rc::clone(&bubble_bounds);
    let hover_icons = (!on_phone && !selecting && !is_block).then(|| HoverIcons {
        ids: ids.clone(),
        bubble: bubble_bounds,
        in_sight: props.in_sight,
        from_me: is_from_me,
        answers,
        held: props.reaction_picker_for.is_some()
            // Several at once, for a picture of them.
            || (cfg!(test)
                && std::env::var("VELO_REVIEW_HOVER")
                    .is_ok_and(|ids| ids.split(' ').any(|id| id == message_id))),
        picker_open: props.reaction_picker_for.as_deref() == Some(message_id.as_str()),
        picker_full: props.reaction_picker_full,
        entity: entity.clone(),
        metrics,
    });
    // The quick reactions float over the icons that open them. Under the
    // bubble is the place of the full grid, and of both without the icons.
    let picker_below = props
        .reaction_picker_for
        .as_ref()
        .filter(|_| props.reaction_picker_full || hover_icons.is_none());

    let row_selector = ids.row.clone();
    let bubble_selector = bubble_id.clone();
    let text_wrap_selector: SharedString = format!("message-text-wrap-{message_id}").into();
    let sticker_header_selector: SharedString = format!("sticker-header-{message_id}").into();
    let sticker_meta_selector: SharedString = format!("sticker-meta-{message_id}").into();

    div()
        .id(ids.row.clone())
        .when(cfg!(test), move |el| {
            el.debug_selector(move || row_selector.to_string())
        })
        .w_full()
        // The row gives before the gutter does: a bubble at its maximum width
        // plus the actions beside it is wider than a narrow pane, and
        // without this the overflow went out through the window's edge.
        .min_w_0()
        .flex()
        .group(ids.group.clone())
        .when(can_double_click_reply, |el| {
            el.on_click(move |event, window, cx| {
                if event.click_count() == 2 {
                    cx.stop_propagation();
                    double_click_reply_entity.update(cx, |app, cx| {
                        app.begin_reply(&double_click_reply_id, window, cx)
                    });
                }
            })
        })
        .map(|el| {
            if props.announcements {
                el.justify_center()
            } else if is_from_me {
                el.justify_end()
            } else {
                el.justify_start()
            }
        })
        .when(props.selecting, |el| {
            let toggle = menu_entity.clone();
            // The circle speaks for the row, so for every photo in an album.
            let toggle_ids = if is_block {
                props.files.iter().map(|f| f.message.id.clone()).collect()
            } else {
                props
                    .album
                    .as_ref()
                    .map_or_else(|| vec![message_id.clone()], Album::ids)
            };
            let toggle_jid = props.chat_jid.clone();
            el.child(
                div()
                    .id(SharedString::from(format!("select-check-{message_id}")))
                    .flex_shrink_0()
                    .size(metrics.selection_mark())
                    // One column down the left edge for both sides of the
                    // conversation: in a sent row the free space goes after
                    // the circle, and a received bubble stays beside it.
                    .self_center()
                    .when(is_from_me, |el| el.mr_auto())
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|el| {
                        if props.selected {
                            el.bg(cx.theme().primary).child(
                                Icon::new(IconName::Check)
                                    .size(metrics.icon_small())
                                    .text_color(cx.theme().background),
                            )
                        } else {
                            el.border_1().border_color(cx.theme().muted_foreground)
                        }
                    })
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        toggle.update(cx, |app, cx| {
                            app.toggle_selections(&toggle_jid, &toggle_ids, cx)
                        });
                    }),
            )
        })
        .when(group_avatar, |el| {
            el.child(picture_room(props.picture_place, metrics))
        })
        .pt(if props.meets_above {
            metrics.bubble_gap_grouped()
        } else {
            metrics.bubble_gap_authored()
        })
        // What hangs under a bubble needs more air than the gap inside a run.
        .when(
            props.meets_below && (can_retry || has_reactions || replies.is_some()),
            |el| el.pb(metrics.space_sm()),
        )
        .items_end()
        .gap(metrics.space_md())
        // The actions sit outside the bubble on the side the reader's eye is
        // not already on, so they never cover the message they act upon. The
        // gutter is there for every row, or a wide bubble would leave no room.
        // While messages are being chosen a click anywhere on the row chooses
        // it, so the actions give their room to the circles. A block of files
        // has none: they could only act upon one of them, and not say which.
        // In the middle, the room is on both sides.
        .when(
            (is_from_me || announcements) && !selecting && !is_block && !on_phone,
            |el| el.child(gutter()),
        )
        .when(is_from_me && !selecting && !is_block && on_phone, |el| {
            el.child(
                div()
                    .flex_shrink_0()
                    // Taller than a bubble of one line, whose distance to its
                    // neighbours it must not widen.
                    .mt(-metrics.space_xs())
                    .invisible()
                    .group_hover(ids.group.clone(), |s| s.visible())
                    .child(render_hover_actions(
                        &ids,
                        message_id.clone(),
                        menu_can_copy,
                        entity.clone(),
                        metrics,
                        cx,
                    )),
            )
        })
        .child(
            v_flex()
                .min_w_0()
                .when(is_from_me, |el| el.items_end())
                .when(!is_from_me, |el| el.items_start())
                // Only the bubble. What hangs under it can be wider.
                .child(Measured::new(measured, 'drawn: {
                    let sender_el = sender_name.map(|name| {
                        // Click a name to message that person,
                        // as in WhatsApp: the way from "who
                        // said that?" to a private reply.
                        let person = message.sender.clone();
                        let person_name = name.to_string();
                        let dm = entity.clone();
                        div()
                            .id(SharedString::from(format!("sender-{message_id}")))
                            .text_size(metrics.text_small())
                            .line_height(metrics.scaled(17.))
                            // Close to the words it introduces. Anything else
                            // keeps the distance parts of a message have.
                            .when(words_only, |el| {
                                el.mb(metrics.space_xxs() - metrics.space_md())
                            })
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(sender_hue)
                            .cursor_pointer()
                            .hover(|style| style.underline())
                            .tooltip({
                                let tip = SharedString::from(
                                    crate::tr!(message_person, name.clone()).to_string(),
                                );
                                move |window, cx| {
                                    gpui_component::tooltip::Tooltip::new(tip.clone())
                                        .build(window, cx)
                                }
                            })
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                let person = person.clone();
                                let person_name = person_name.clone();
                                dm.update(cx, |app, cx| {
                                    app.message_person(person, Some(person_name), window, cx)
                                });
                            })
                            .child(name)
                    });
                    if is_block {
                        let last = props.files.last().map_or(&message, |file| &file.message);
                        let meta = render_meta(
                            &last.id,
                            props.sender_device,
                            format_time_local(&last.timestamp).into(),
                            last.delivery_in(props.is_own_number),
                            is_from_me,
                            None,
                            false,
                            metrics,
                            cx,
                        )
                        .into_any_element();
                        break 'drawn v_flex()
                            .id(bubble_id)
                            .debug_selector(move || bubble_selector.to_string())
                            .gap(metrics.space_xs())
                            .children((has_sender_name || !message.forwarded.is_no()).then(|| {
                                style_bubble_surface(
                                    h_flex()
                                        .map(|el| {
                                            if is_from_me {
                                                el.self_end()
                                            } else {
                                                el.self_start()
                                            }
                                        })
                                        .gap(metrics.space_sm())
                                        .rounded_full()
                                        .px(metrics.space_md())
                                        .py(metrics.space_xxs()),
                                    bubble_bg,
                                    is_from_me,
                                    false,
                                    cx,
                                )
                                .children(sender_el)
                                .children(render_forwarded(
                                    message.forwarded,
                                    is_from_me,
                                    metrics,
                                    cx,
                                ))
                            }))
                            .child(files::render_block(
                                props.files,
                                corners,
                                meta,
                                &files::Sheet {
                                    chat_jid: &props.chat_jid,
                                    entity: entity.clone(),
                                    layout,
                                    is_from_me,
                                    bubble_bg,
                                    selecting,
                                    posting_blocked: props.posting_blocked,
                                },
                                cx,
                            ))
                            .into_any_element();
                    }
                    let quote_el = message.quoted.as_ref().map(|quoted| {
                        render_quote(
                            quoted,
                            QuotePlace {
                                sender_is_self: props.quoted_sender_is_self,
                                in_own_bubble: is_from_me,
                                starts_run: props.starts_run,
                                under_name: sender_el.is_some(),
                                from_group: props.quoted_group.clone(),
                            },
                            props.quote_image.as_ref(),
                            &message_id,
                            entity.clone(),
                            metrics,
                            cx,
                        )
                        .into_any_element()
                    });
                    // Passing a message on drops what it answered, so the two
                    // are never both there.
                    let quote_el = quote_el.or_else(|| {
                        render_forwarded(message.forwarded, is_from_me, metrics, cx)
                            .map(IntoElement::into_any_element)
                    });
                    let has_bare_header = bare && (sender_el.is_some() || quote_el.is_some());
                    let header_el = message
                        .business
                        .as_ref()
                        .filter(|business| !has_picture || !business.header.is_empty())
                        .map(|_| {
                            business::render_header(
                                content.business(),
                                props.selection_order,
                                link_ink,
                                metrics,
                                cx,
                            )
                        });

                    let text_el = (message.poll.is_none() && !content.is_empty()).then(|| {
                        let text_wrap_id: SharedString =
                            format!("message-text-wrap-{message_id}").into();
                        div()
                            .id(text_wrap_id)
                            .when(cfg!(test), move |el| {
                                el.debug_selector(move || text_wrap_selector.to_string())
                            })
                            // The row it shares with the time has the padding,
                            // except on a business card, where it is alone.
                            .when(has_picture && message.business.is_some(), |el| {
                                el.px(words_x)
                            })
                            // A flex item's minimum is its *min-content* width
                            // unless told otherwise, and for one unbroken
                            // 60-character word that is the whole word. The
                            // bubble's max width then clamped the box while the
                            // text kept drawing past it, across the
                            // conversation and out of the window.
                            .min_w_0()
                            .text_size(metrics.text_message())
                            .font_weight(gpui::FontWeight::NORMAL)
                            .line_height(gpui::relative(content.leading))
                            .text_color(cx.theme().foreground)
                            // Double-clicking message text selects words in
                            // SelectableRichText; do not bubble that second click
                            // up to the row's double-click-to-reply handler.
                            .on_click(|event, _, cx| {
                                if event.click_count() >= 2 {
                                    cx.stop_propagation();
                                }
                            })
                            .child(render_rich_text(
                                content,
                                ids.selection_key.clone(),
                                props.selection_order.saturating_mul(3).saturating_add(1),
                                link_ink,
                                cx,
                            ))
                    });
                    // A business card has a footer and buttons under its text,
                    // and the time goes after all of it. Emoji without a bubble
                    // have the time under them.
                    let (own_text, line_text) = if message.business.is_some() || only_emoji {
                        (text_el, None)
                    } else {
                        (None, text_el)
                    };

                    // The row's gap is the air after the last word. A pin
                    // stands nearer to the time.
                    let beside_time = metrics.space_md() - metrics.bubble_padding_x();
                    let meta_row = div()
                        .flex()
                        .flex_wrap()
                        .items_end()
                        // With no text beside it the time still ends the row.
                        .justify_end()
                        .gap_x(metrics.bubble_padding_x())
                        .gap_y(metrics.space_xs())
                        .when(has_picture && words_under_picture, |el| {
                            el.px(words_x).pb(words_y)
                        })
                        .when(has_link && !link_alone, |el| {
                            el.px(words_x)
                                .pt(metrics.space_md())
                                .pb(metrics.bubble_padding_bottom() - metrics.media_inset())
                        })
                        .children(
                            link.as_ref()
                                .filter(|_| link_alone)
                                .map(|link| link.site(link_ink, metrics)),
                        )
                        .when(time_on_picture, |el| {
                            el.px(metrics.space_sm())
                                .py(metrics.space_xxs())
                                .rounded_full()
                                .bg(parts::picture_backing(cx))
                        })
                        .when_some(line_text, |el, text| el.child(text.flex_1()))
                        .when(props.pinned, |el| {
                            el.child(
                                gpui_component::Icon::new(crate::components::ProductIcon::Pin)
                                    .size(metrics.icon_small())
                                    .mr(beside_time)
                                    .when(!bare && !time_on_picture && !time_on_file, |el| {
                                        el.mb(-metrics.space_xs())
                                    })
                                    .text_color(if time_on_picture {
                                        parts::on_scrim(cx)
                                    } else {
                                        parts::subtle(cx)
                                    }),
                            )
                        })
                        .child(
                            div()
                                .debug_selector(|| format!("time-{message_id}"))
                                .flex_shrink_0()
                                // A little lower than the words, which do not
                                // move for it. A site is no taller than it.
                                .when(
                                    !bare && !time_on_picture && !time_on_file && !link_alone,
                                    |el| el.mb(-metrics.space_xs()),
                                )
                                .child(render_meta(
                                    &message_id,
                                    props.sender_device,
                                    time,
                                    status,
                                    is_from_me,
                                    edited.then(|| ids.edited.clone()),
                                    time_on_picture,
                                    metrics,
                                    cx,
                                )),
                        )
                        .when(bare, |el| {
                            let sticker_meta_selector = sticker_meta_selector.clone();
                            style_bubble_surface(
                                el.when(cfg!(test), move |el| {
                                    el.debug_selector(move || sticker_meta_selector.to_string())
                                })
                                .px(metrics.space_md())
                                .py(metrics.space_xxs())
                                .rounded_full(),
                                bubble_bg,
                                is_from_me,
                                props.selected,
                                cx,
                            )
                            // A frame around the emoji would be a bubble again.
                            .when(failed && only_emoji, |el| {
                                el.border_1().border_color(cx.theme().danger)
                            })
                        });

                    let (picture_time, meta_row) = if time_on_picture || time_on_file {
                        (Some(meta_row), None)
                    } else {
                        (None, Some(meta_row))
                    };
                    let (link_el, meta_row) = match link {
                        Some(link) => {
                            let (foot, meta_row) = if link_alone {
                                (meta_row.map(IntoElement::into_any_element), None)
                            } else {
                                let site = h_flex().child(link.site(link_ink, metrics));
                                (Some(site.into_any_element()), meta_row)
                            };
                            let place = cards::LinkPlace {
                                outgoing: is_from_me,
                                corners,
                                words_over: words_over_picture,
                                words_under: !link_alone,
                            };
                            let link = cards::render_link(
                                link,
                                &message,
                                place,
                                foot.unwrap_or_else(|| gpui::Empty.into_any_element()),
                                entity.clone(),
                                metrics,
                                cx,
                            );
                            (Some(link), meta_row)
                        }
                        None => (None, meta_row),
                    };

                    div()
                        .id(bubble_id)
                        .when(cfg!(test), move |el| {
                            el.debug_selector(move || bubble_selector.to_string())
                        })
                        .max_w(layout.max_bubble_width())
                        .when(bare, |el| {
                            el.when(props.selected, |el| {
                                el.rounded(metrics.radius_bubble())
                                    .p(metrics.space_xxs())
                                    .bg(cx.theme().primary.opacity(0.18))
                            })
                            .when(failed && !only_emoji, |el| {
                                el.rounded(metrics.radius_bubble())
                                    .border_1()
                                    .border_color(cx.theme().danger)
                            })
                        })
                        .when(!bare, |el| {
                            // The guarantee, not the fix: whatever a child does
                            // with an unbreakable token, a URL, or a caption, it
                            // is painted inside the bubble or not at all.
                            el.overflow_hidden()
                                .map(|el| {
                                    if framed {
                                        el.p(inset)
                                    } else {
                                        el.px(metrics.bubble_padding_x())
                                            .pt(metrics.bubble_padding_y())
                                            .pb(metrics.bubble_padding_bottom())
                                    }
                                })
                                .map(|el| {
                                    let el = rounded_corners(el, corners);
                                    style_bubble_surface(
                                        el,
                                        bubble_bg,
                                        is_from_me,
                                        props.selected,
                                        cx,
                                    )
                                })
                                .when(failed, |el| el.border_1().border_color(cx.theme().danger))
                        })
                        // The whole bubble answers the pointer over its link.
                        .when(link_alone, |el| {
                            let strength = 0.07;
                            el.relative().group(link_pointed.clone()).child(
                                rounded_corners(div(), corners)
                                    .absolute()
                                    .inset_0()
                                    .group_hover(link_pointed.clone(), |style| {
                                        style.bg(cx.theme().foreground.opacity(strength))
                                    }),
                            )
                        })
                        .children((!menu_links.is_empty() && !selecting).then(|| {
                            let builder = Rc::clone(&menu_builder);
                            let id = menu_id.clone();
                            let target = menu_entity.clone();
                            let bubble = Rc::clone(&menu_bounds);
                            let inset = metrics.bubble_padding_x();
                            keyboard_menu::KeyboardMenu {
                                message_id: message_id.clone(),
                                corners,
                                open: Box::new(move |window, cx| {
                                    let at = bubble.get().map_or_else(
                                        Default::default,
                                        |b: gpui::Bounds<Pixels>| {
                                            b.origin + gpui::point(inset, inset)
                                        },
                                    );
                                    target.update(cx, |app, cx| {
                                        app.open_message_menu(
                                            &id,
                                            at,
                                            Rc::clone(&builder),
                                            window,
                                            cx,
                                        )
                                    });
                                }),
                            }
                        }))
                        .child(
                            v_flex()
                                .when_some(frame_width, |el, width| el.w(width))
                                .gap(if has_link {
                                    Pixels::ZERO
                                } else if bare {
                                    metrics.space_xs()
                                } else {
                                    metrics.space_md()
                                })
                                .when(bare && is_from_me, |el| el.items_end())
                                .when(bare && !is_from_me, |el| el.items_start())
                                .map(|el| {
                                    if has_bare_header {
                                        let sticker_header_selector =
                                            sticker_header_selector.clone();
                                        el.child(
                                            style_bubble_surface(
                                                div()
                                                    .when(cfg!(test), move |el| {
                                                        el.debug_selector(move || {
                                                            sticker_header_selector.to_string()
                                                        })
                                                    })
                                                    .max_w(layout.max_bubble_width())
                                                    .map(|el| {
                                                        // Over emoji it is only the
                                                        // name, a pill like the time's.
                                                        if only_emoji {
                                                            el.rounded_full()
                                                                .px(metrics.space_md())
                                                                .py(metrics.space_xxs())
                                                        } else {
                                                            rounded_corners(el, corners)
                                                                .px(metrics.bubble_padding_x())
                                                                .pt(metrics.bubble_padding_y())
                                                                // The tile ends the header, as
                                                                // near to its edge as beside it.
                                                                .pb(if quote_el.is_some() {
                                                                    metrics.space_sm()
                                                                } else {
                                                                    metrics.bubble_padding_bottom()
                                                                })
                                                        }
                                                    }),
                                                bubble_bg,
                                                is_from_me,
                                                props.selected,
                                                cx,
                                            )
                                            .child(
                                                v_flex()
                                                    .gap(metrics.space_md())
                                                    .children(sender_el)
                                                    .children(quote_el),
                                            ),
                                        )
                                    } else if framed {
                                        // The link's own card is close under a
                                        // name, its picture is not.
                                        let quoting = quote_el.is_some();
                                        el.when(words_over_picture, |el| {
                                            el.child(
                                                v_flex()
                                                    .gap(metrics.space_md())
                                                    .px(words_x)
                                                    .pt(words_y)
                                                    .when(has_link && quoting, |el| {
                                                        el.pb(metrics.space_md())
                                                    })
                                                    .when(
                                                        has_link && !quoting && link_apart,
                                                        |el| el.pb(metrics.space_sm()),
                                                    )
                                                    .children(sender_el)
                                                    .children(quote_el)
                                                    .children(header_el),
                                            )
                                        })
                                    } else {
                                        el.children(sender_el)
                                            .children(quote_el)
                                            .children(header_el)
                                    }
                                })
                                .children(message.poll.as_ref().map(|poll| {
                                    render_poll(
                                        poll,
                                        props.chat_jid.clone(),
                                        &message_id,
                                        &props.poll_marks,
                                        is_from_me,
                                        entity.clone(),
                                        metrics,
                                        cx,
                                    )
                                }))
                                .children(message.location.as_ref().map(|place| {
                                    cards::render_location(
                                        place,
                                        &message,
                                        props.card_image.clone(),
                                        layout,
                                        cx,
                                    )
                                }))
                                .children(link_el)
                                .when_some(visible_media.cloned(), |el, media_content| {
                                    if is_file {
                                        let file = props
                                            .files
                                            .into_iter()
                                            .next()
                                            .unwrap_or_else(|| FileTile::of(message.clone()));
                                        let page = if words_over_picture {
                                            Corners::all(gpui::Pixels::ZERO)
                                        } else {
                                            corners
                                        };
                                        return el.child(files::render_single(
                                            file,
                                            page,
                                            words_under_picture,
                                            picture_time.map(IntoElement::into_any_element),
                                            &files::Sheet {
                                                chat_jid: &props.chat_jid,
                                                entity: entity.clone(),
                                                layout,
                                                is_from_me,
                                                bubble_bg,
                                                selecting,
                                                posting_blocked: props.posting_blocked,
                                            },
                                            cx,
                                        ));
                                    }
                                    // A picture gets a box of its own, which
                                    // the time can be placed against.
                                    let (bubble, el) = if has_picture {
                                        let boxed = div()
                                            .relative()
                                            .debug_selector(|| format!("picture-{message_id}"));
                                        (Some(el), boxed)
                                    } else {
                                        (None, el)
                                    };
                                    let corners = picture_corners(
                                        corners,
                                        words_over_picture,
                                        words_under_picture,
                                        metrics,
                                    );
                                    let drawn = if let Some(album) = props.album.as_ref() {
                                        el.child(render_album(
                                            album,
                                            &props.chat_jid,
                                            props.posting_blocked,
                                            selecting,
                                            corners,
                                            entity.clone(),
                                            layout,
                                            cx,
                                        ))
                                    } else {
                                        render_media_content(
                                            el,
                                            media_content,
                                            message_id.clone(),
                                            is_playing,
                                            entity.clone(),
                                            MediaProps {
                                                chat_jid: props.chat_jid.clone(),
                                                video_poster: props.video_poster.clone(),
                                                decoded_image: props.decoded_image.clone(),
                                                audio: props.audio,
                                                playback_speed: props.playback_speed,
                                                transcript: props.transcript.clone(),
                                                listened: audio::played_label(
                                                    message.is_from_me,
                                                    message.status,
                                                ),
                                                is_downloading: props.is_downloading,
                                                is_preparing: props.is_preparing,
                                                sticker_size: layout.sticker_size(),
                                                picture_size: picture_size.unwrap_or_default(),
                                                picture_corners: corners,
                                            },
                                            cx,
                                        )
                                    };
                                    let Some(bubble) = bubble else {
                                        return drawn;
                                    };
                                    bubble.child(drawn.when_some(picture_time, |el, time| {
                                        el.child(
                                            div()
                                                .absolute()
                                                .bottom(metrics.space_sm())
                                                .right(metrics.space_sm())
                                                .debug_selector(|| {
                                                    format!("picture-time-{message_id}")
                                                })
                                                .child(time),
                                        )
                                    }))
                                })
                                .children(own_text)
                                .children(message.business.as_ref().map(|business| {
                                    div().when(has_picture, |el| el.px(words_x)).child(
                                        business::render_footer(
                                            business,
                                            content.business(),
                                            props.selection_order,
                                            link_ink,
                                            metrics,
                                            cx,
                                        ),
                                    )
                                }))
                                // Text and its trailing meta share one line
                                // box, so a short message is a short bubble.
                                .children(meta_row),
                        )
                        .into_any_element()
                }))
                .when(can_retry, |el| {
                    // Sending again is a command, not a surface: a styled div
                    // has no keyboard activation, so a failed message would
                    // only be recoverable with a pointer.
                    el.child(
                        div().mt(metrics.space_xs()).child(
                            Button::new(ids.retry.clone())
                                .label(crate::tr!(NotSentRetry))
                                .ghost()
                                .danger()
                                .xsmall()
                                .tooltip(crate::tr!(SendThisMessageAgain))
                                .cursor_pointer()
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    retry_entity.update(cx, |app, cx| {
                                        app.retry_send(&retry_id, window, cx)
                                    });
                                }),
                        ),
                    )
                })
                .when_some(replies, |el, count| {
                    let (chat, id) = (props.chat_jid.clone(), message_id.clone());
                    let target = entity.clone();
                    let selector = format!("thread-replies-{message_id}");
                    // The reactions overlap the bubble's edge, so this goes
                    // above them only when there are none.
                    el.child(
                        div()
                            .mt(metrics.space_xs())
                            .debug_selector(move || selector)
                            .child(
                                Button::new(SharedString::from(format!("replies-{message_id}")))
                                    .icon(crate::components::ProductIcon::Reply)
                                    .label(crate::app::thread_replies::button_label(count))
                                    .ghost()
                                    .xsmall()
                                    .tab_stop(true)
                                    .cursor_pointer()
                                    .on_click(move |_, window, cx| {
                                        cx.stop_propagation();
                                        target.update(cx, |app, cx| {
                                            app.open_thread_replies(&chat, &id, window, cx)
                                        });
                                    }),
                            ),
                    )
                })
                .when_some(picker_below, |el, picked| {
                    el.child(crate::motion::pop_in(
                        div().child(if props.reaction_picker_full {
                            render_full_reaction_picker(
                                picked,
                                &props.reaction_picker_query,
                                props.reaction_picker_search.clone(),
                                props.reaction_picker_stickers.as_ref(),
                                entity.clone(),
                                metrics,
                                cx,
                            )
                            .into_any_element()
                        } else {
                            render_reaction_picker(picked, entity.clone(), metrics, cx)
                                .into_any_element()
                        }),
                        SharedString::from(format!("reaction-picker-in-{picked}")),
                    ))
                })
                .when(has_reactions, |el| {
                    let chips = div().child(render_reactions_with_total(
                        message.reactions.clone(),
                        is_from_me,
                        props.chat_jid.ends_with("@newsletter"),
                        props.reaction_faces,
                        &props.reaction_stickers,
                        &props.chat_jid,
                        &message.id,
                        layout.max_bubble_width(),
                        entity.clone(),
                        metrics,
                        cx,
                    ));
                    // They overlap a bubble's edge. Without a bubble that is
                    // where the time is, so they go below it.
                    let chips = chips.when(bare, |el| {
                        el.pt(metrics.reaction_overlap() + metrics.space_xs())
                    });
                    if let Some(at) = props.reaction_at
                        && !cx.reduce_motion()
                    {
                        el.child(crate::motion::message_in(
                            chips,
                            gpui::ElementId::Name(format!("reaction-{}", message.id).into()),
                            at,
                            true,
                            metrics.space_lg(),
                        ))
                    } else {
                        el.child(chips)
                    }
                }),
        )
        .when(
            (!is_from_me || announcements) && !selecting && !is_block && !on_phone,
            |el| el.child(gutter()),
        )
        .when(!is_from_me && !selecting && !is_block && on_phone, |el| {
            el.child(
                div()
                    .flex_shrink_0()
                    // Taller than a bubble of one line, whose distance to its
                    // neighbours it must not widen.
                    .mt(-metrics.space_xs())
                    .invisible()
                    .group_hover(ids.group.clone(), |s| s.visible())
                    .child(render_hover_actions(
                        &ids,
                        message_id.clone(),
                        menu_can_copy,
                        entity,
                        metrics,
                        cx,
                    )),
            )
        })
        // After the bubble, whose bounds they stand beside.
        .children(hover_icons)
        // The tiles of an album or a block are chosen one by one, so they take
        // the click.
        .when(
            props.selecting && props.album.is_none() && !is_block,
            |el| {
                // A sheet over the row rather than a click on it: every control
                // inside the bubble (a photo's viewer, a voice note, a link)
                // would otherwise fire under the click that was meant to choose
                // the message. The sheet takes the pointer, and the check circle
                // above it toggles the same way.
                let toggle = menu_entity.clone();
                let toggle_id = message_id.clone();
                let toggle_jid = props.chat_jid.clone();
                el.child(
                    div()
                        .id(SharedString::from(format!("select-sheet-{message_id}")))
                        .absolute()
                        .inset_0()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            toggle.update(cx, |app, cx| {
                                app.toggle_selection(&toggle_jid, &toggle_id, cx)
                            });
                        }),
                )
            },
        )
        // Right-click, at the pointer: the app draws the menu and the pill
        // over the window, so the row keeps no surface of its own.
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            // Choosing messages is a left-click job; a right-click during it
            // would put a command card over the list being built.
            if selecting {
                return;
            }
            cx.stop_propagation();
            let builder = menu_builder.clone();
            let id = menu_id.clone();
            menu_entity.update(cx, |app, cx| {
                app.open_message_menu(&id, event.position, builder, window, cx);
            });
        })
        .into_any_element()
}

/// What Copy has to work with: a picture already in hand, a file already
/// downloaded, or text. A preview thumbnail is none of them, because copying
/// it would hand over a smaller file than the sender sent.
fn can_copy(message: &ChatMessage, saved: bool) -> bool {
    let has_text = message
        .business
        .as_ref()
        .map_or(!message.content.is_empty(), |business| {
            !business.summary().is_empty()
        });
    let media = message
        .media
        .as_ref()
        .filter(|_| !crate::labs::hidden_by_delete(message));
    has_text
        || saved
        || media.is_some_and(|media| {
            (!media.data_is_preview && !media.data.is_empty())
                || (crate::platform::download::SUPPORTS_SAVED_FILE_ACTIONS
                    && media.downloadable.is_some())
        })
}

/// The commands for one message: the bubble's own, or one photo's in an album.
/// They are read when the menu is asked for, not on every frame of the row.
fn message_menu(
    message: &Arc<ChatMessage>,
    chat_jid: &SharedString,
    links: Arc<[SharedString]>,
    saved: bool,
    pinned: bool,
    can_reply: bool,
) -> crate::app::message_menu::MenuBuilder {
    menu_for(message, chat_jid, links, saved, pinned, can_reply, false)
}

/// The same, for a row that may have the words of its voice message under it,
/// and for a menu asked for from the keyboard.
pub(crate) fn menu_for(
    message: &Arc<ChatMessage>,
    chat_jid: &SharedString,
    links: Arc<[SharedString]>,
    saved: bool,
    pinned: bool,
    can_reply: bool,
    transcribed: bool,
) -> crate::app::message_menu::MenuBuilder {
    let message = Arc::clone(message);
    let jid = chat_jid.clone();
    Rc::new(move |window, cx| {
        let selection = gpui_base::TextSelection::selected_text(window, cx);
        message_commands(
            &message,
            &jid,
            &links,
            saved,
            pinned,
            can_reply,
            transcribed,
            selection,
        )
    })
}

/// Every command `message` has now, in the order the list shows them. Which
/// of them go in the row of icons is `message_menu::Sorted`'s to say.
#[expect(clippy::too_many_arguments, reason = "one call, and each is a fact")]
fn message_commands(
    message: &ChatMessage,
    jid: &SharedString,
    links: &[SharedString],
    saved: bool,
    pinned: bool,
    can_reply: bool,
    transcribed: bool,
    selection: String,
) -> Vec<MenuEntry> {
    let now_ms = wacore::time::now_millis();
    let id: SharedString = message.id.clone().into();
    let channel = jid.ends_with("@newsletter");
    let hidden = crate::labs::hidden_by_delete(message);
    let has_media = message.media.is_some() && !hidden;
    let sent = !message.is_from_me || message.status.has_left_this_device();
    // Anything with content that has reached the store: not a deleted
    // placeholder, not a system line, not ours still on its way out.
    let forwardable = !message.revoked && message.system.is_none() && sent;
    let mut entries = Vec::new();
    // Each address in full over what can be done with it: the text shows it
    // short, and a link answers only the pointer there.
    for (ix, target) in links.iter().enumerate() {
        if links[..ix].contains(target) {
            continue;
        }
        entries.push(
            MenuEntry::new(
                Command::OpenLink,
                crate::tr!(OpenLink),
                IconName::ExternalLink,
                OpenMessageLink {
                    url: target.clone(),
                },
            )
            .under(target.clone()),
        );
        entries.push(MenuEntry::new(
            Command::CopyLink,
            crate::tr!(CopyLink),
            IconName::Copy,
            crate::app::CopyLiteral {
                text: target.clone(),
            },
        ));
    }
    if can_reply {
        entries.push(MenuEntry::new(
            Command::Reply,
            crate::tr!(Reply),
            ProductIcon::Reply,
            ReplyToMessage { id: id.clone() },
        ));
    }
    if jid.ends_with("@g.us") && !message.is_from_me && forwardable {
        entries.push(MenuEntry::new(
            Command::ReplyPrivately,
            crate::tr!(ReplyPrivately),
            ProductIcon::Reply,
            crate::app::ReplyPrivately { id: id.clone() },
        ));
    }
    // A picture or a file is copied as well as words, and the name says which.
    if can_copy(message, saved) {
        entries.push(MenuEntry::new(
            Command::Copy,
            if has_media {
                crate::tr!(Copy)
            } else {
                crate::tr!(CopyText)
            },
            IconName::Copy,
            CopyMessage {
                jid: jid.clone(),
                id: id.clone(),
            },
        ));
    }
    if crate::app::editing::can_edit_text(message, now_ms) {
        entries.push(MenuEntry::new(
            Command::Edit,
            crate::tr!(Edit),
            ProductIcon::Pencil,
            EditMessage { id: id.clone() },
        ));
    }
    if forwardable {
        entries.push(MenuEntry::new(
            Command::Forward,
            crate::tr!(Forward),
            ProductIcon::Forward,
            crate::app::forward::ForwardMessage {
                jid: jid.clone(),
                id: id.clone(),
            },
        ));
    }
    // Our own sent messages, once the server has them: before that there is
    // nothing to have been delivered. A channel post has no receipts at all.
    if message.is_from_me && !message.revoked && sent && !channel {
        entries.push(MenuEntry::new(
            Command::Info,
            crate::tr!(MessageInfoTitle),
            IconName::Info,
            crate::app::message_info::ShowMessageInfo {
                jid: jid.clone(),
                id: id.clone(),
            },
        ));
    }
    if !selection.is_empty() && !hidden {
        entries.push(MenuEntry::new(
            Command::CopySelection,
            crate::tr!(CopySelection),
            IconName::Copy,
            crate::app::CopyLiteral {
                text: selection.into(),
            },
        ));
    }
    if has_media && let Some(text) = crate::components::media_viewer::caption_text(message) {
        entries.push(MenuEntry::new(
            Command::CopyCaption,
            crate::tr!(CopyCaption),
            IconName::Copy,
            crate::app::CopyLiteral {
                text: text.to_owned().into(),
            },
        ));
    }
    // Only while there is a file to fetch: a text message has none, and one
    // already saved has nothing left to fetch.
    // Download is offered only while there is a file to fetch: a text message
    // has none, and one already saved has nothing left to fetch. A document
    // keeps it, because saving that one again is a wish of its own.
    let document = has_media
        && message
            .media
            .as_ref()
            .is_some_and(|media| media.media_type == velo_core::MediaType::Document);
    if has_media && (!saved || document) {
        entries.push(MenuEntry::new(
            Command::Download,
            if document && crate::platform::download::SUPPORTS_SAVED_FILE_ACTIONS {
                crate::tr!(DownloadToFolder)
            } else {
                crate::tr!(Download)
            },
            ProductIcon::Download,
            DownloadMessage { id: id.clone() },
        ));
    }
    if document {
        entries.extend(files::commands(&id, saved));
    }
    // Written down on this computer, so it costs nobody anything to offer.
    if !hidden && crate::app::transcripts::can_transcribe(message) {
        entries.push(MenuEntry::new(
            Command::Transcribe,
            if transcribed {
                crate::tr!(HideTranscript)
            } else {
                crate::tr!(Transcribe)
            },
            ProductIcon::VoiceTyping,
            crate::app::transcripts::Transcribe {
                jid: jid.clone(),
                id: id.clone(),
                hide: transcribed,
            },
        ));
    }
    if has_media && crate::app::sticker_maker::can_make(message) {
        let sticker = message
            .media
            .as_ref()
            .is_some_and(|media| media.media_type == velo_core::MediaType::Sticker);
        entries.push(MenuEntry::new(
            Command::MakeSticker,
            if sticker {
                crate::tr!(AddToMyStickers)
            } else {
                crate::tr!(MakeSticker)
            },
            ProductIcon::Sticker,
            crate::app::sticker_maker::MakeSticker {
                jid: jid.clone(),
                id: id.clone(),
            },
        ));
    }
    // A channel says how many reacted and not who.
    if !message.reactions.is_empty() && !channel {
        entries.push(MenuEntry::new(
            Command::Reactions,
            crate::tr!(Reactions),
            ProductIcon::Smile,
            crate::app::reactors::ShowReactors {
                jid: jid.clone(),
                id: id.clone(),
            },
        ));
    }
    if forwardable {
        entries.push(MenuEntry::new(
            Command::Star,
            if message.starred {
                crate::tr!(Unstar)
            } else {
                crate::tr!(Star)
            },
            IconName::Star,
            ToggleStarredMessage {
                jid: jid.clone(),
                id: id.clone(),
            },
        ));
    }
    if forwardable && !channel && !jid.ends_with("@broadcast") {
        use crate::app::message_pins::SetPin;
        use velo_core::MessagePinPeriod;

        let set = |period| SetPin {
            jid: jid.clone(),
            id: id.clone(),
            period,
        };
        entries.push(if pinned {
            MenuEntry::new(Command::Pin, crate::tr!(Unpin), ProductIcon::Pin, set(None))
        } else {
            MenuEntry::choices(
                Command::Pin,
                crate::tr!(Pin),
                ProductIcon::Pin,
                [
                    (crate::tr!(PinFor24Hours), MessagePinPeriod::Hours24),
                    (crate::tr!(PinFor7Days), MessagePinPeriod::Days7),
                    (crate::tr!(PinFor30Days), MessagePinPeriod::Days30),
                ]
                .map(|(label, period)| (label, set(Some(period)))),
            )
        });
    }
    {
        use crate::app::reminders::{RemindMe, RemindWhen};
        entries.push(MenuEntry::choices(
            Command::RemindMe,
            crate::tr!(RemindMe),
            IconName::Bell,
            [
                RemindWhen::InFifteenMinutes,
                RemindWhen::InAnHour,
                RemindWhen::TomorrowMorning,
                RemindWhen::TomorrowEvening,
            ]
            .map(|when| {
                (
                    when.label(),
                    RemindMe {
                        jid: jid.clone(),
                        id: id.clone(),
                        when,
                    },
                )
            }),
        ));
    }
    if !message.revoked && message.system.is_none() {
        entries.push(MenuEntry::new(
            Command::Select,
            crate::tr!(Select),
            ProductIcon::SelectBox,
            SelectMessage {
                jid: jid.clone(),
                id: id.clone(),
            },
        ));
    }
    if message.resend().is_some() {
        entries.push(MenuEntry::new(
            Command::SendAgain,
            crate::tr!(SendAgain),
            ProductIcon::RotateCw,
            RetryMessage { id: id.clone() },
        ));
    }
    // One Delete: whether "for everyone" is on offer is the confirmation's
    // question, answered there from the same rules.
    if can_delete_sent(message, false, now_ms) || can_delete_sent(message, true, now_ms) {
        entries.push(MenuEntry::new(
            Command::Delete,
            crate::tr!(Delete),
            ProductIcon::Trash,
            DeleteMessage {
                jid: jid.clone(),
                id,
            },
        ));
    }
    entries
}

/// Whether a message is drawn straight on the conversation, its time in a small
/// pill: a sticker, or nothing but a few emoji.
pub(crate) fn is_drawn_without_bubble(message: &ChatMessage) -> bool {
    is_lone_sticker(message) || emoji_only::of_message(message).is_some()
}

fn is_lone_sticker(message: &ChatMessage) -> bool {
    !message.revoked
        && message.content.is_empty()
        && message.business.is_none()
        && message.poll.is_none()
        && message
            .media
            .as_ref()
            .is_some_and(|media| media.media_type == velo_core::MediaType::Sticker)
}

/// The corners of one bubble in its run.
///
/// Only the side the message came from changes, so authorship survives even
/// when the two bubble colours are close. There a bubble is tight where it
/// meets its neighbour, and the last one keeps the tail.
pub(super) fn bubble_corners(
    is_from_me: bool,
    starts_run: bool,
    ends_run: bool,
    metrics: Metrics,
) -> Corners<Pixels> {
    let round = metrics.radius_bubble();
    let joint = metrics.radius_bubble_joint();
    let top = if starts_run { round } else { joint };
    let bottom = if ends_run {
        metrics.radius_bubble_tail()
    } else {
        joint
    };
    if is_from_me {
        Corners {
            top_right: top,
            bottom_right: bottom,
            ..Corners::all(round)
        }
    } else {
        Corners {
            top_left: top,
            bottom_left: bottom,
            ..Corners::all(round)
        }
    }
}

/// The corners of a photo or video in a bubble with these corners.
///
/// They run parallel to the bubble's own, so the edge between the two is even
/// around the curve. Beside words there is no curve to follow, and they are
/// the tail's. None is quite square, not even where the run is tightest.
fn picture_corners(
    bubble: Corners<Pixels>,
    words_over: bool,
    words_under: bool,
    metrics: Metrics,
) -> Corners<Pixels> {
    let inset = metrics.media_inset();
    let inner = |radius: Pixels| (radius - inset).max(inset * 0.5);
    let beside_words = inner(metrics.radius_bubble_tail());
    let over = |radius| {
        if words_over {
            beside_words
        } else {
            inner(radius)
        }
    };
    let under = |radius| {
        if words_under {
            beside_words
        } else {
            inner(radius)
        }
    };
    Corners {
        top_left: over(bubble.top_left),
        top_right: over(bubble.top_right),
        bottom_left: under(bubble.bottom_left),
        bottom_right: under(bubble.bottom_right),
    }
}

pub(super) fn rounded_corners<E: Styled>(el: E, corners: Corners<Pixels>) -> E {
    el.rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_bl(corners.bottom_left)
        .rounded_br(corners.bottom_right)
}

/// Apply the theme's bubble fill and border to a bubble, sticker header, or pill.
pub(super) fn style_bubble_surface<E: Styled>(
    el: E,
    bubble_bg: gpui::Hsla,
    is_from_me: bool,
    selected: bool,
    cx: &App,
) -> E {
    let product = cx.product();
    if let Some(glass) = &product.glass {
        let edge = if selected {
            cx.theme().primary
        } else {
            glass.edge
        };
        liquid_glass::glass_panel(
            el.bg(glass.bubble(is_from_me))
                .border_1()
                .border_color(edge),
            Surface::Bubble,
            cx,
        )
    } else {
        let styled = el.bg(bubble_bg);
        if selected {
            styled.bg(cx.theme().primary.opacity(0.18))
        } else {
            styled
        }
    }
}

/// The line that says a message was passed on, over what it holds.
fn render_forwarded(
    forwarded: velo_core::Forwarded,
    is_from_me: bool,
    metrics: Metrics,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let words = match forwarded {
        velo_core::Forwarded::No => return None,
        velo_core::Forwarded::Yes => crate::tr!(Forwarded),
        velo_core::Forwarded::ManyTimes => crate::tr!(ForwardedManyTimes),
    };
    // The ink the time has on either kind of bubble.
    let ink = if is_from_me {
        let product = cx.product();
        product.hsla(product.ticks.sent.delivered)
    } else {
        parts::subtle(cx)
    };
    Some(
        h_flex()
            .debug_selector(|| "forwarded".into())
            .flex_shrink_0()
            .items_center()
            .gap(metrics.space_xs())
            .text_size(metrics.text_small())
            .text_color(ink)
            .child(
                Icon::from(crate::components::ProductIcon::Forward)
                    .size(metrics.icon_small())
                    .text_color(ink),
            )
            .child(div().italic().child(words)),
    )
}

/// The time and, on our own messages, its tick; what it was sent from before
/// them, where that is shown.
#[allow(clippy::too_many_arguments)]
fn render_meta(
    message_id: &str,
    device: Option<velo_core::SenderDevice>,
    time: SharedString,
    status: Option<velo_core::MessageStatus>,
    is_from_me: bool,
    edited: Option<SharedString>,
    on_picture: bool,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let product = cx.product();
    // On the sent bubble the meta uses the delivered tick's resolved ink: it
    // lifts out of the bubble's own hue on solid themes and follows the
    // glass rule on translucent ones.
    let colour = if on_picture {
        parts::on_scrim(cx)
    } else if is_from_me {
        product.hsla(product.ticks.sent.delivered)
    } else {
        parts::subtle(cx)
    };
    let time: SharedString = if edited.is_some() {
        format!("· {time}").into()
    } else {
        time
    };

    h_flex()
        .when(cfg!(test), |el| {
            let selector = format!("meta-{message_id}");
            el.debug_selector(move || selector)
        })
        .flex_shrink_0()
        .items_center()
        .gap(metrics.space_xs())
        // One height with and without ticks, so the figures of every message
        // stand at the same place.
        .h(metrics.icon_inline())
        .line_height(gpui::relative(1.))
        .children(device.map(|device| render_sender_device(device, message_id, colour, metrics)))
        .children(edited.map(|edited_id| {
            let selector = edited_id.clone();
            div()
                .id(edited_id)
                .debug_selector(move || selector.to_string())
                .text_size(metrics.text_meta())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(colour)
                .child(crate::tr!(Edited))
        }))
        .child(
            parts::meta()
                .text_size(metrics.text_meta())
                .text_color(colour)
                .child(time),
        )
        .children(status.map(|status| {
            let size = metrics.icon_inline();
            if on_picture {
                picture_status_ticks(status, size, cx).into_any_element()
            } else {
                bubble_status_ticks(status, size, cx).into_any_element()
            }
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quick(message: &ChatMessage, saved: bool) -> Vec<Command> {
        sorted(message, "peer@example.invalid", saved).0
    }

    /// The commands of the icon row, then those of the list.
    fn sorted(message: &ChatMessage, jid: &str, saved: bool) -> (Vec<Command>, Vec<Command>) {
        let jid = SharedString::from(jid.to_owned());
        let entries =
            message_commands(message, &jid, &[], saved, false, true, false, String::new());
        let mut all: Vec<Command> = entries.iter().map(|entry| entry.command).collect();
        let sorted = crate::app::message_menu::Sorted::new(entries);
        let quick = sorted.commands(sorted.quick());
        let list = sorted.commands(sorted.list());
        let delete = sorted.commands(sorted.delete());
        assert!(delete.iter().all(|command| *command == Command::Delete));
        let mut shown = [quick.clone(), list.clone(), delete].concat();
        all.sort();
        shown.sort();
        assert_eq!(all, shown, "every command is shown exactly once");
        (quick, list)
    }

    fn sent(text: &str) -> ChatMessage {
        let mut message = ChatMessage::new_outgoing("own".into(), text.into());
        message.status = velo_core::MessageStatus::Sent;
        message
    }

    fn received(text: &str) -> ChatMessage {
        ChatMessage::new_incoming("theirs".into(), "peer@example.invalid".into(), text.into())
    }

    #[test]
    fn the_icon_row_offers_what_suits_the_message() {
        use Command::*;

        assert_eq!(
            sorted(&received("hello"), "peer@example.invalid", false),
            (
                vec![Reply, Copy, Forward, Star],
                vec![Pin, RemindMe, Select]
            )
        );
        assert_eq!(
            sorted(&sent("hello"), "peer@example.invalid", false),
            (
                vec![Reply, Copy, Edit, Forward],
                vec![Info, Star, Pin, RemindMe, Select]
            )
        );
        let mut old = sent("hello");
        old.timestamp -= chrono::TimeDelta::hours(1);
        assert_eq!(quick(&old, false), [Reply, Copy, Forward, Star]);
    }

    #[test]
    fn a_photo_with_words_keeps_its_own_commands_in_the_list() {
        use Command::*;

        let mut photo = sent("The hanging");
        let mut media =
            velo_core::MediaContent::image(Arc::new(vec![1]), "image/jpeg".into(), false);
        media.caption = Some("The hanging".into());
        photo.media = Some(media);
        photo.is_text = false;
        photo.reactions.insert("❤️".into(), vec!["a".into()]);
        assert_eq!(
            sorted(&photo, "peer@example.invalid", false),
            (
                vec![Reply, Copy, Forward, Star],
                vec![
                    Info,
                    CopyCaption,
                    Download,
                    MakeSticker,
                    Reactions,
                    Pin,
                    RemindMe,
                    Select
                ]
            )
        );
    }

    #[test]
    fn the_next_useful_command_takes_an_empty_place() {
        use Command::*;

        let mut sticker = received("");
        let mut media = velo_core::MediaContent::sticker(
            Arc::new(Vec::new()),
            "image/webp".into(),
            false,
            false,
        );
        media.downloadable = None;
        sticker.media = Some(media);
        sticker.is_text = false;
        assert_eq!(quick(&sticker, false), [Reply, Forward, Star, Download]);

        let mut failed = sent("hello");
        failed.status = velo_core::MessageStatus::Failed;
        assert_eq!(quick(&failed, false), [Reply, Copy, SendAgain, Select]);

        let mut deleted = received("");
        deleted.revoked = true;
        assert_eq!(
            sorted(&deleted, "peer@example.invalid", false),
            (vec![Reply], vec![RemindMe])
        );
    }

    #[test]
    fn only_somebody_elses_message_in_a_group_is_answered_in_private() {
        let offered = |message: &ChatMessage, jid| {
            let (_, list) = sorted(message, jid, false);
            list.contains(&Command::ReplyPrivately)
        };
        assert!(offered(&received("hello"), "999000@g.us"));
        assert!(!offered(&sent("hello"), "999000@g.us"));
        assert!(!offered(&received("hello"), "peer@example.invalid"));
    }

    #[test]
    fn a_channel_post_has_no_pin() {
        let (_, list) = sorted(&received("news"), "news@newsletter", false);
        assert_eq!(list, [Command::RemindMe, Command::Select]);
    }

    use crate::theme::metrics::Density;

    #[test]
    fn a_run_is_tight_only_where_its_bubbles_meet() {
        let metrics = Metrics::new(16.0, Density::Comfortable);
        let round = metrics.radius_bubble();
        let joint = metrics.radius_bubble_joint();
        let tail = metrics.radius_bubble_tail();
        assert!(joint < tail && tail < round);

        for (starts_run, ends_run, top, bottom) in [
            (true, true, round, tail),
            (true, false, round, joint),
            (false, false, joint, joint),
            (false, true, joint, tail),
        ] {
            let sent = bubble_corners(true, starts_run, ends_run, metrics);
            assert_eq!((sent.top_right, sent.bottom_right), (top, bottom));
            assert_eq!((sent.top_left, sent.bottom_left), (round, round));

            let received = bubble_corners(false, starts_run, ends_run, metrics);
            assert_eq!((received.top_left, received.bottom_left), (top, bottom));
            assert_eq!((received.top_right, received.bottom_right), (round, round));
        }
    }

    #[test]
    fn a_picture_follows_the_corners_of_its_bubble() {
        for rem in [12.0, 16.0, 24.0] {
            for density in Density::ALL {
                let metrics = Metrics::new(rem, density);
                let inset = metrics.media_inset();
                let bubble = bubble_corners(true, false, true, metrics);
                let alone = picture_corners(bubble, false, false, metrics);
                assert_eq!(alone.top_left, bubble.top_left - inset);
                assert_eq!(alone.bottom_right, bubble.bottom_right - inset);
                // The join is as tight, and still a corner.
                assert!(alone.top_right <= alone.bottom_right);
                assert!(alone.top_right > Pixels::ZERO);

                let between = picture_corners(bubble, true, true, metrics);
                assert_eq!(between, Corners::all(alone.bottom_right));
            }
        }
    }
}
