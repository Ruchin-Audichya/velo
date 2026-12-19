//! One message in the timeline.
//!
//! The time and its tick sit inline at the end of the last line rather than
//! on a row of their own, which is what lets a one-word message be a
//! one-word bubble. Nothing here predicts a height: the list measures each row
//! as it lays it out, so a padding changed in this file cannot drift out of
//! step with a number kept elsewhere.

pub mod audio;
pub(crate) mod business;
mod media;
mod poll;
mod quote;
mod reactions;
mod system;

use crate::retained_image::RetainedImage;
use crate::theme::liquid_glass::{self, Surface};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderImage,
    SharedString, StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Icon, IconName, Sizable as _, h_flex, v_flex};

pub use audio::SPEEDS;
pub use system::render_encryption_notice;

use media::{MediaProps, render_media_content};
pub(crate) use media::{decode_sticker, sticker_payload_is_valid};
use poll::render_poll;
use quote::render_quote;
pub use reactions::{reaction_pill_height, render_reaction_pill};
use reactions::{
    render_full_reaction_picker, render_hover_actions, render_reaction_picker, render_reactions,
};

use crate::app::{
    BubbleIds, CopyMessage, DeleteMessage, DownloadMessage, EditMessage, OpenMessageLink,
    ReplyToMessage, RetryMessage, SelectMessage, ToggleStarredMessage, WhatsAppApp,
    can_delete_sent,
};
use crate::components::parts;
use crate::components::{BubbleText, ProductIcon, bubble_status_ticks, render_rich_text};
use crate::responsive::ResponsiveLayout;
use crate::theme::{ActiveProductTheme as _, Metrics};
use crate::utils::format_time_local;
use crate::video::VideoPlayerState;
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
    /// Last vote requested here, not a confirmed vote.
    pub attempted_vote: Option<u32>,
    pub playing_message_id: Option<String>,
    pub is_group: bool,
    /// Whether the conversation is with your own number, which is what makes
    /// a sent message read the moment it lands.
    pub is_own_number: bool,
    /// Resolved while the list holds the app, so rendering never re-enters it.
    pub quoted_sender_is_self: bool,
    /// First message of a run by this author, which is what earns the sender
    /// name and the wider gap above.
    pub starts_run: bool,
    pub video_player_state: Option<VideoPlayerState>,
    pub video_frame: Option<Arc<RenderImage>>,
    pub decoded_image: Option<RetainedImage>,
    /// Where this clip's playback is, when this clip is the one playing.
    ///
    /// Read out by the list rather than looked up here: the virtual list has
    /// already leased the app to build this row, and reading that entity a
    /// second time inside the row panics. Every value a bubble needs from the
    /// app comes through this struct for that reason.
    pub audio: Option<AudioProgress>,
    pub playback_speed: f32,
    /// Whether this message's media is being fetched right now.
    pub is_downloading: bool,
    /// Exact native file produced by this message's download, if still known.
    pub saved_document_path: Option<std::path::PathBuf>,
    /// Whether the quick-react strip is open under this bubble. Travels
    /// with the row for the reason the ids do: reading the app here would
    /// re-enter the entity the virtual list already leased to build it.
    pub reaction_picker_open: bool,
    /// Whether that open picker is the full grid behind the menu pill's
    /// "+", with the search text and box it filters by.
    pub reaction_picker_full: bool,
    pub reaction_picker_query: String,
    pub reaction_picker_search: Option<Entity<gpui_component::input::InputState>>,
    /// Whether this window has pinned this message. Session memory, for
    /// the reason its home gives: the store has no pin column yet.
    pub pinned: bool,
    /// Whether select mode is open in this chat, and whether this message
    /// is one of the chosen. The check and the tint both read from here.
    pub selecting: bool,
    pub selected: bool,
    /// Whether its downloaded audio is being decoded or retimed for playback.
    pub is_preparing: bool,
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
    let menu_message = message.clone();
    let status = message.delivery_in(props.is_own_number);
    let edited = message.edited && !message.revoked;
    let is_playing = props.playing_message_id.as_deref() == Some(message_id.as_str());
    let has_reactions = !message.reactions.is_empty();

    // A name if anyone has one, and the number if nobody does. The number is
    // drawn rather than stored: `sender_name` only ever gains a value, so a
    // row stamped with a number could never take the push name that arrives
    // after it, and everyone unknown would stay a number for the session.
    let sender_name: Option<SharedString> = (props.is_group && !is_from_me && props.starts_run)
        .then(|| SharedString::from(message.author_label().into_owned()));
    // The sender's own hue, so a group reads as a conversation between people
    // rather than a wall of one colour.
    let sender_hue = cx.product().speaker(&message.sender);

    let product = cx.product();
    let bubble_bg = if is_from_me {
        product.hsla(product.palette.message_sent)
    } else {
        product.hsla(product.palette.message_received)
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
    let menu_text = message
        .business
        .as_ref()
        .map_or_else(|| message.content.clone(), |business| business.summary());
    let menu_failed = can_retry;
    let menu_jid = props.chat_jid.clone();
    let now_ms = wacore::time::now_millis();
    let menu_delete_for_me = can_delete_sent(&message, false, now_ms);
    // Anything with content that has reached the store: not a deleted
    // placeholder, not a system line, not ours still on its way out.
    let menu_forwardable = !message.revoked
        && message.system.is_none()
        && (!message.is_from_me || message.status.has_left_this_device());
    let menu_delete_for_everyone = can_delete_sent(&message, true, now_ms);
    // Our own sent messages, once the server has them: before that there is
    // nothing to have been delivered.
    let menu_info = message.is_from_me && !message.revoked && message.status.has_left_this_device();
    // A refcount, not a rescan: the row's text already parsed these when the
    // timeline was built, and the targets were shared then.
    let menu_links = content.link_targets().clone();
    // The keyboard route to the same addresses, beside the menu entries
    // below: the inline ranges answer only the pointer and the menu opens on
    // right-click alone, so keyboard users tab to these instead.
    let link_buttons = menu_links.clone();
    // What Copy has to work with, decided here because the bytes and the
    // saved path both travelled with the row: a picture already in hand, a
    // file already downloaded, or text. A preview thumbnail is neither —
    // copying it would hand over a smaller file than the sender sent.
    let menu_has_media = message.media.is_some() && !crate::labs::hidden_by_delete(&message);
    let menu_media_in_hand = message.media.as_ref().is_some_and(|media| {
        !crate::labs::hidden_by_delete(&message) && !media.data_is_preview && !media.data.is_empty()
    });
    let menu_can_copy = !menu_text.is_empty()
        || menu_media_in_hand
        || props.saved_document_path.is_some()
        || (menu_has_media
            && crate::platform::download::SUPPORTS_SAVED_FILE_ACTIONS
            && message
                .media
                .as_ref()
                .is_some_and(|m| m.downloadable.is_some()));
    // Download is offered only while there is a file to fetch: a text
    // message has none, and one already saved has nothing left to fetch.
    let menu_download = menu_has_media && props.saved_document_path.is_none();
    let menu_pinned = props.pinned;
    let selecting = props.selecting;
    let menu_entity = entity.clone();
    // The list is built when the row is right-clicked rather than here: the
    // card is drawn at window level, so it can float above the timeline with
    // the reaction pill on a card of its own above it. Everything the list
    // needs is read off the row now, because the builder outlives this call.
    let menu_builder: crate::app::message_menu::MenuBuilder = {
        let id = menu_id.clone();
        let jid = menu_jid.clone();
        let message = Arc::clone(&menu_message);
        let links = menu_links.clone();
        Rc::new(move |mut menu, window, cx| {
            // Never taller than the window, with room left above for the
            // pill that floats over it.
            menu = menu
                .scrollable(true)
                .max_h(window.viewport_size().height * 0.85);
            if menu_info {
                menu = menu.menu_with_icon(
                    crate::tr!(MessageInfoTitle),
                    Icon::new(IconName::Info),
                    Box::new(crate::app::message_info::ShowMessageInfo {
                        jid: jid.clone(),
                        id: id.clone().into(),
                    }),
                );
            }
            menu = menu.menu_with_icon(
                crate::tr!(Reply),
                Icon::from(ProductIcon::Reply),
                Box::new(ReplyToMessage {
                    id: id.clone().into(),
                }),
            );
            let selection = gpui_base::TextSelection::selected_text(window, cx);
            if !selection.is_empty() && !crate::labs::hidden_by_delete(&message) {
                menu = menu.menu_with_icon(
                    "Copy selection",
                    Icon::new(IconName::Copy),
                    Box::new(crate::app::CopyLiteral {
                        text: selection.into(),
                    }),
                );
            }
            // Copy covers the picture and the file as well as the words,
            // and says which it is offering. With nothing in hand to copy
            // the entry stays, greyed, the way WhatsApp leaves it.
            menu = menu.menu_with_icon_and_disabled(
                if menu_has_media {
                    crate::tr!(Copy)
                } else {
                    crate::tr!(CopyText)
                },
                Icon::new(IconName::Copy),
                Box::new(CopyMessage {
                    jid: jid.clone(),
                    id: id.clone().into(),
                }),
                !menu_can_copy,
            );
            if menu_has_media
                && let Some(text) = crate::components::media_viewer::caption_text(&message)
            {
                menu = menu.menu_with_icon(
                    crate::tr!(CopyCaption),
                    Icon::new(IconName::Copy),
                    Box::new(crate::app::CopyLiteral {
                        text: text.to_owned().into(),
                    }),
                );
            }
            if crate::app::editing::can_edit_text(&message, wacore::time::now_millis()) {
                menu = menu.menu_with_icon(
                    crate::tr!(Edit),
                    Icon::from(ProductIcon::Pencil),
                    Box::new(EditMessage {
                        id: id.clone().into(),
                    }),
                );
            }
            if menu_forwardable {
                menu = menu.menu_with_icon(
                    crate::tr!(Forward),
                    Icon::from(ProductIcon::Forward),
                    Box::new(crate::app::forward::ForwardMessage {
                        jid: jid.clone(),
                        id: id.clone().into(),
                    }),
                );
            }
            if !message.revoked
                && menu_forwardable
                && !jid.ends_with("@newsletter")
                && !jid.ends_with("@broadcast")
            {
                use crate::app::message_pins::SetPin;
                use velo_core::MessagePinPeriod;

                let id: gpui::SharedString = id.clone().into();
                if menu_pinned {
                    menu = menu.menu_with_icon(
                        crate::tr!(Unpin),
                        Icon::from(ProductIcon::Pin),
                        Box::new(SetPin {
                            jid: jid.clone(),
                            id,
                            period: None,
                        }),
                    );
                } else {
                    let jid = jid.clone();
                    menu = menu.submenu_with_icon(
                        Some(Icon::from(ProductIcon::Pin)),
                        crate::tr!(Pin),
                        window,
                        cx,
                        move |submenu, _, _| {
                            [
                                (crate::tr!(PinFor24Hours), MessagePinPeriod::Hours24),
                                (crate::tr!(PinFor7Days), MessagePinPeriod::Days7),
                                (crate::tr!(PinFor30Days), MessagePinPeriod::Days30),
                            ]
                            .into_iter()
                            .fold(
                                submenu,
                                |submenu, (label, period)| {
                                    submenu.menu(
                                        label,
                                        Box::new(SetPin {
                                            jid: jid.clone(),
                                            id: id.clone(),
                                            period: Some(period),
                                        }),
                                    )
                                },
                            )
                        },
                    );
                }
            }
            if menu_forwardable {
                menu = menu.menu_with_icon(
                    if message.starred {
                        crate::tr!(Unstar)
                    } else {
                        crate::tr!(Star)
                    },
                    Icon::new(IconName::Star),
                    Box::new(ToggleStarredMessage {
                        jid: jid.clone(),
                        id: id.clone().into(),
                    }),
                );
            }
            if !message.revoked && message.system.is_none() {
                menu = menu.menu_with_icon(
                    crate::tr!(Select),
                    Icon::from(ProductIcon::SelectBox),
                    Box::new(SelectMessage {
                        jid: jid.clone(),
                        id: id.clone().into(),
                    }),
                );
            }
            if menu_download {
                menu = menu.menu_with_icon(
                    crate::tr!(Download),
                    Icon::from(ProductIcon::Download),
                    Box::new(DownloadMessage {
                        id: id.clone().into(),
                    }),
                );
            }
            menu = menu.submenu_with_icon(
                Some(Icon::new(IconName::Bell)),
                crate::tr!(RemindMe),
                window,
                cx,
                {
                    let jid = jid.clone();
                    let id: gpui::SharedString = id.clone().into();
                    move |submenu, _, _| {
                        use crate::app::reminders::{RemindMe, RemindWhen};
                        [
                            RemindWhen::InFifteenMinutes,
                            RemindWhen::InAnHour,
                            RemindWhen::TomorrowMorning,
                            RemindWhen::TomorrowEvening,
                        ]
                        .into_iter()
                        .fold(submenu, |submenu, when| {
                            submenu.menu(
                                when.label(),
                                Box::new(RemindMe {
                                    jid: jid.clone(),
                                    id: id.clone(),
                                    when,
                                }),
                            )
                        })
                    }
                },
            );
            // One command per address, naming what it opens: the inline
            // ranges answer only the pointer, and a menu item is activatable
            // once the menu is open, which those ranges never are.
            for target in links.iter() {
                menu = menu
                    .menu_with_icon(
                        crate::tr!(open_target, target),
                        Icon::new(IconName::ExternalLink),
                        Box::new(OpenMessageLink {
                            url: target.clone(),
                        }),
                    )
                    .menu_with_icon(
                        if links.len() == 1 {
                            crate::tr!(CopyLink).to_owned()
                        } else {
                            format!("{} · {target}", crate::tr!(CopyLink))
                        },
                        Icon::new(IconName::Copy),
                        Box::new(crate::app::CopyLiteral {
                            text: target.clone(),
                        }),
                    );
            }
            // One Delete line: whether "for everyone" is on offer is the
            // confirmation's question, answered there from the same rules.
            if menu_delete_for_me || menu_delete_for_everyone {
                menu = menu.separator().menu_with_icon(
                    crate::tr!(Delete),
                    Icon::from(ProductIcon::Trash),
                    Box::new(DeleteMessage {
                        jid: jid.clone(),
                        id: id.clone().into(),
                    }),
                );
            }
            if menu_failed {
                menu.separator().menu_with_icon(
                    crate::tr!(SendAgain),
                    Icon::from(ProductIcon::RotateCw),
                    Box::new(RetryMessage {
                        id: id.clone().into(),
                    }),
                )
            } else {
                menu
            }
        })
    };

    div()
        .id(ids.row.clone())
        .w_full()
        // The row gives before the gutter does: a bubble at its maximum width
        // plus the action bar beside it is wider than a narrow pane, and
        // without this the overflow went out through the window's edge.
        .min_w_0()
        .flex()
        .group(ids.group.clone())
        .map(|el| {
            if is_from_me {
                el.justify_end()
            } else {
                el.justify_start()
            }
        })
        .pt(if props.starts_run {
            metrics.bubble_gap_authored()
        } else {
            metrics.bubble_gap_grouped()
        })
        .items_end()
        .gap(metrics.space_md())
        // The action bar sits outside the bubble on the side the reader's eye
        // is not already on, so it never covers the message it acts upon.
        .when(is_from_me, |el| {
            el.child(
                div()
                    .flex_shrink_0()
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
        .when(props.selecting, |el| {
            let toggle = menu_entity.clone();
            let toggle_id = message_id.clone();
            let toggle_jid = props.chat_jid.clone();
            el.child(
                div()
                    .id(SharedString::from(format!("select-check-{message_id}")))
                    .flex_shrink_0()
                    .size(metrics.touch_target())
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
                            el.border_1().border_color(cx.theme().border)
                        }
                    })
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        toggle.update(cx, |app, cx| {
                            app.toggle_selection(&toggle_jid, &toggle_id, cx)
                        });
                    }),
            )
        })
        .child(
            v_flex()
                .min_w_0()
                .when(is_from_me, |el| el.items_end())
                .when(!is_from_me, |el| el.items_start())
                .child(
                    div()
                        .id(bubble_id)
                        .max_w(layout.max_bubble_width())
                        // The guarantee, not the fix: whatever a child does
                        // with an unbreakable token, a URL, or a caption, it
                        // is painted inside the bubble or not at all.
                        .overflow_hidden()
                        .px(metrics.bubble_padding_x())
                        .py(metrics.bubble_padding_y())
                        // Asymmetric corners: the tight one marks the side the
                        // message came from, so authorship survives even when
                        // the two bubble colours are close.
                        .rounded(metrics.radius_bubble())
                        .map(|el| {
                            if is_from_me {
                                el.rounded_br(metrics.radius_bubble_tail())
                            } else {
                                el.rounded_bl(metrics.radius_bubble_tail())
                            }
                        })
                        .map(|el| {
                            if let Some(glass) = &product.glass {
                                let edge = if props.selected {
                                    cx.theme().primary
                                } else {
                                    glass.edge
                                };
                                el.bg(glass.bubble(is_from_me))
                                    .border_1()
                                    .border_color(edge)
                                    .map(|el| liquid_glass::glass_panel(el, Surface::Bubble, cx))
                            } else {
                                el.bg(bubble_bg).when(props.selected, |el| {
                                    el.bg(cx.theme().primary.opacity(0.18))
                                })
                            }
                        })
                        .when(failed, |el| el.border_1().border_color(cx.theme().danger))
                        .child(
                            v_flex()
                                .gap(metrics.space_md())
                                .children(sender_name.map(|name| {
                                    // Click a name to message that person,
                                    // as in WhatsApp: the way from "who
                                    // said that?" to a private reply.
                                    let person = message.sender.clone();
                                    let person_name = name.to_string();
                                    let dm = entity.clone();
                                    div()
                                        .id(SharedString::from(format!("sender-{message_id}")))
                                        .text_size(metrics.text_small())
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(sender_hue)
                                        .cursor_pointer()
                                        .hover(|style| style.underline())
                                        .tooltip({
                                            let tip = SharedString::from(
                                                crate::tr!(message_person, name.clone())
                                                    .to_string(),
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
                                                app.message_person(
                                                    person,
                                                    Some(person_name),
                                                    window,
                                                    cx,
                                                )
                                            });
                                        })
                                        .child(name)
                                }))
                                .children(message.quoted.as_ref().map(|quoted| {
                                    render_quote(
                                        quoted,
                                        props.quoted_sender_is_self,
                                        entity.clone(),
                                        metrics,
                                        cx,
                                    )
                                }))
                                .children(message.business.as_ref().map(|_| {
                                    business::render_header(
                                        content.business(),
                                        props.selection_order,
                                        metrics,
                                        cx,
                                    )
                                }))
                                .children(message.poll.as_ref().map(|poll| {
                                    render_poll(
                                        poll,
                                        props.chat_jid.clone(),
                                        &message_id,
                                        props.attempted_vote,
                                        None,
                                        entity.clone(),
                                        metrics,
                                        cx,
                                    )
                                }))
                                .when_some(
                                    message
                                        .media
                                        .clone()
                                        .filter(|_| !crate::labs::hidden_by_delete(&message)),
                                    |el, media_content| {
                                        render_media_content(
                                            el,
                                            media_content,
                                            message_id.clone(),
                                            is_playing,
                                            entity.clone(),
                                            MediaProps {
                                                chat_jid: props.chat_jid.clone(),
                                                video_player_state: props.video_player_state,
                                                video_frame: props.video_frame.clone(),
                                                decoded_image: props.decoded_image.clone(),
                                                audio: props.audio,
                                                playback_speed: props.playback_speed,
                                                listened: audio::played_label(
                                                    message.is_from_me,
                                                    message.status,
                                                ),
                                                is_downloading: props.is_downloading,
                                                is_preparing: props.is_preparing,
                                                saved_document_path: props
                                                    .saved_document_path
                                                    .clone(),
                                                max_media_size: layout.max_media_size(),
                                                sticker_size: layout.sticker_size(),
                                            },
                                            cx,
                                        )
                                    },
                                )
                                // Text and its trailing meta share one line
                                // box, so a short message is a short bubble.
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_end()
                                        .gap(metrics.space_md())
                                        .when(message.poll.is_none() && !content.is_empty(), |el| {
                                            el.child(
                                                div()
                                                    .flex_1()
                                                    // A flex item's minimum is
                                                    // its *min-content* width
                                                    // unless told otherwise,
                                                    // and for one unbroken
                                                    // 60-character word that
                                                    // is the whole word. The
                                                    // bubble's max width then
                                                    // clamped the box while
                                                    // the text kept drawing
                                                    // past it, across the
                                                    // conversation and out of
                                                    // the window.
                                                    .min_w_0()
                                                    .text_size(metrics.text_message())
                                                    .font_weight(gpui::FontWeight::NORMAL)
                                                    .line_height(gpui::relative(content.leading))
                                                    .text_color(cx.theme().foreground)
                                                    .child(render_rich_text(
                                                        content,
                                                        ids.selection_key.clone(),
                                                        props
                                                            .selection_order
                                                            .saturating_mul(3)
                                                            .saturating_add(1),
                                                        cx,
                                                    )),
                                            )
                                        })
                                        .when(props.pinned, |el| {
                                            el.child(
                                                gpui_component::Icon::new(
                                                    crate::components::ProductIcon::Pin,
                                                )
                                                .size(metrics.icon_small())
                                                .text_color(parts::subtle(cx)),
                                            )
                                        })
                                        .child(render_meta(
                                            time,
                                            status,
                                            is_from_me,
                                            edited,
                                            ids.edited.clone(),
                                            metrics,
                                            cx,
                                        )),
                                )
                                .children(message.business.as_ref().map(|business| {
                                    business::render_footer(
                                        business,
                                        content.business(),
                                        props.selection_order,
                                        metrics,
                                        cx,
                                    )
                                })),
                        ),
                )
                .when(!link_buttons.is_empty(), |el| {
                    // Opening an address is a command, so each one is a
                    // `Button` — that is what carries focus and keyboard
                    // activation, which the inline ranges never have. One
                    // per address, naming what it opens, like the menu
                    // entries below.
                    // Shown on hover, like the other per-message actions:
                    // always-visible, they read as a stray line of text
                    // under every message with a link in it.
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .max_w(layout.max_bubble_width())
                            .gap(metrics.space_xxs())
                            .mt(metrics.space_xs())
                            .invisible()
                            .group_hover(ids.group.clone(), |s| s.visible())
                            .children(link_buttons.iter().enumerate().map(|(ix, target)| {
                                let url = target.clone();
                                Button::new(SharedString::from(format!(
                                    "open-link-{message_id}-{ix}"
                                )))
                                .label(crate::tr!(open_target, target))
                                .ghost()
                                .xsmall()
                                .tooltip(crate::tr!(open_target, target))
                                .cursor_pointer()
                                .on_click(
                                    move |_, window, cx| {
                                        if velo_core::parse_whatsapp_invite(&url).is_some() {
                                            window.dispatch_action(
                                                Box::new(crate::app::OpenMessageLink {
                                                    url: url.clone().into(),
                                                }),
                                                cx,
                                            );
                                        } else {
                                            cx.open_url(&url);
                                        }
                                    },
                                )
                            })),
                    )
                })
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
                                    retry_entity.update(cx, |app, cx| {
                                        app.retry_send(&retry_id, window, cx)
                                    });
                                }),
                        ),
                    )
                })
                .when(props.reaction_picker_open, |el| {
                    el.child(crate::motion::pop_in(
                        div().child(if props.reaction_picker_full {
                            render_full_reaction_picker(
                                &message_id,
                                &props.reaction_picker_query,
                                props.reaction_picker_search.clone(),
                                entity.clone(),
                                metrics,
                                cx,
                            )
                            .into_any_element()
                        } else {
                            render_reaction_picker(&message_id, entity.clone(), metrics, cx)
                                .into_any_element()
                        }),
                        SharedString::from(format!("reaction-picker-in-{message_id}")),
                    ))
                })
                .when(has_reactions, |el| {
                    let chips = div().child(render_reactions(
                        message.reactions.clone(),
                        is_from_me,
                        metrics,
                        cx,
                    ));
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
        .when(!is_from_me, |el| {
            el.child(
                div()
                    .flex_shrink_0()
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
        .when(props.selecting, |el| {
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
        })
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

/// The time and, on our own messages, its tick.
fn render_meta(
    time: SharedString,
    status: Option<velo_core::MessageStatus>,
    is_from_me: bool,
    edited: bool,
    edited_id: SharedString,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let product = cx.product();
    // On the sent bubble the muted ink is unreadable against the brand
    // colour, so the meta lifts out of the bubble's own hue instead.
    let colour = if is_from_me && product.glass.is_some() {
        product.hsla(product.palette.muted_foreground)
    } else if is_from_me {
        product.hsla(
            product
                .palette
                .message_sent
                .mix(product.palette.foreground, 0.55),
        )
    } else {
        parts::subtle(cx)
    };

    h_flex()
        .flex_shrink_0()
        .items_center()
        .gap(metrics.space_xs())
        .children(edited.then(|| {
            let selector = edited_id.clone();
            div()
                .id(edited_id)
                .debug_selector(move || selector.to_string())
                .text_size(metrics.text_micro())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(colour)
                .child(crate::tr!(Edited))
        }))
        .child(
            parts::meta()
                .text_size(metrics.text_micro())
                .text_color(colour)
                .child(time),
        )
        .children(status.map(|status| bubble_status_ticks(status, metrics.icon_small(), cx)))
}
