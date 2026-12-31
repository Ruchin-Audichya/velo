//! The conversation sidebar: title, search, filters, list, account.

mod filters;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Entity, FocusHandle, IntoElement, ParentElement, Pixels, Size, Styled, div, prelude::*,
    size,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::InputState;
use gpui_component::{Icon, IconName, VirtualListScrollHandle};
use gpui_component::{scroll::Scrollbar, v_virtual_list};

use crate::app::{
    ChatFilter, ChatListCache, Destination, SelectDown, SelectUp, ToggleSelectedCommunity,
    WhatsAppApp,
};
use crate::components::{EmptyState, render_chat_item};
use crate::components::{command_button::CommandButton, parts};
use crate::responsive::ResponsiveLayout;
use crate::theme::Metrics;

use filters::render_filters;

const CHAT_LIST_CONTEXT: &str = "ChatList";

/// What the virtual list of chats updates to have its rows built.
///
/// It updates the view it is given on every frame. Were that the app, each
/// frame would change what the rows of the conversation beside it were built
/// from, and scrolling the conversation would build them all again.
pub struct ChatListRows;

impl gpui::Render for ChatListRows {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// Everything the sidebar draws, gathered by the caller so this stays a pure
/// function of one frame's state.
pub struct ChatListProps<'a> {
    pub rows: Entity<ChatListRows>,
    pub wrapped_year: Option<i32>,
    pub cache: ChatListCache,
    pub destination: Destination,
    pub loading: bool,
    pub selected_jid: Option<String>,
    pub filter: ChatFilter,
    pub unread_count: usize,
    /// Whether a search is narrowing the list, which changes what an empty
    /// list means.
    pub is_searching: bool,
    pub search_input: Option<&'a Entity<InputState>>,
    pub channel_follow: Option<&'a Entity<InputState>>,
    pub media: Option<Arc<dyn crate::session::MediaCache>>,
    /// Messages from every chat that match the search, when one is running.
    pub message_hits: Vec<crate::app::global_search::GlobalHit>,
    pub message_hits_loading: bool,
}

/// The linked-device row at the foot of the sidebar.
pub struct AccountSummary {
    pub name: String,
    pub status: String,
    pub is_healthy: bool,
    /// The account's own profile picture, from its own chat, when loaded.
    pub avatar_key: Option<String>,
}

/// One size per row, reused while the geometry and the count hold.
///
/// A thread local because this is the window's own thread and the value is a
/// per-frame convenience rather than state anybody owns; the key is
/// everything the sizes are derived from, so a base-font change or a resize
/// rebuilds them and nothing else does.
fn row_sizes(rows: usize, width: Pixels, height: Pixels) -> Rc<Vec<Size<Pixels>>> {
    /// The sizes and everything they were derived from.
    type Cached = (usize, Pixels, Pixels, Rc<Vec<Size<Pixels>>>);
    thread_local! {
        static SIZES: RefCell<Option<Cached>> = const { RefCell::new(None) };
    }
    SIZES.with(|held| {
        let mut held = held.borrow_mut();
        if let Some((count, w, h, sizes)) = held.as_ref()
            && *count == rows
            && *w == width
            && *h == height
        {
            return Rc::clone(sizes);
        }
        let sizes: Rc<Vec<Size<Pixels>>> = Rc::new(vec![size(width, height); rows]);
        *held = Some((rows, width, height, Rc::clone(&sizes)));
        sizes
    })
}

pub fn render_chat_list(
    props: ChatListProps<'_>,
    scroll_handle: &VirtualListScrollHandle,
    focus_handle: &FocusHandle,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();
    let entity_for_up = entity.clone();
    let entity_for_down = entity.clone();
    let entity_for_toggle = entity.clone();

    let base = if layout.is_mobile() {
        div().w_full()
    } else {
        div().w(layout.sidebar_width())
    };

    base.id("chat-list-container")
        .key_context(CHAT_LIST_CONTEXT)
        .track_focus(focus_handle)
        .on_action(move |_: &SelectUp, window, cx| {
            entity_for_up.update(cx, |app, cx| app.select_previous_chat(window, cx));
        })
        .on_action(move |_: &SelectDown, window, cx| {
            entity_for_down.update(cx, |app, cx| app.select_next_chat(window, cx));
        })
        .on_action(move |_: &ToggleSelectedCommunity, window, cx| {
            entity_for_toggle.update(cx, |app, cx| app.toggle_selected_community(window, cx));
        })
        .flex()
        .flex_col()
        .h_full()
        .bg(crate::theme::material::panel(cx, cx.theme().sidebar))
        // The invisible trailing resize handle remains in views/chat.
        .map(|el| {
            if layout.is_list_folded() {
                return el.child(render_unfold(metrics));
            }
            el.child(render_title_bar(
                props.destination,
                entity.clone(),
                metrics,
                cx,
            ))
            .children(
                props
                    .search_input
                    .cloned()
                    .map(|input| render_search(input, metrics, cx)),
            )
            .when_some(props.wrapped_year, |el, year| {
                el.child(crate::app::wrapped::banner(year, entity.clone()))
            })
            .when(props.destination == Destination::Channels, |el| {
                el.children(props.channel_follow.cloned().map(|input| {
                    let follow = entity.clone();
                    div()
                        .flex_shrink_0()
                        .px(metrics.space_lg())
                        .pb(metrics.space_md())
                        .flex()
                        .items_center()
                        .gap(metrics.space_sm())
                        .child(
                            div()
                                .flex_1()
                                .child(crate::components::text_field(&input).rounded_full()),
                        )
                        .child(
                            Button::new("channel-follow")
                                .outline()
                                .rounded_full()
                                .label(crate::tr!(FollowChannel))
                                .tab_stop(true)
                                .on_click(move |_, _window, cx| {
                                    let jid = input.read(cx).value().to_string();
                                    follow.update(cx, |app, cx| app.follow_channel(jid, cx));
                                }),
                        )
                }))
            })
            .when(props.destination == Destination::Chats, |el| {
                el.child(render_filters(
                    props.filter,
                    props.unread_count,
                    entity.clone(),
                    metrics,
                    cx,
                ))
            })
            .when(
                props.is_searching
                    && (props.message_hits_loading || !props.message_hits.is_empty()),
                |el| {
                    el.child(render_message_hits(
                        &props.message_hits,
                        props.message_hits_loading,
                        entity.clone(),
                        metrics,
                        cx,
                    ))
                },
            )
        })
        .child(render_rows(
            &props,
            scroll_handle,
            entity,
            layout,
            metrics,
            cx,
        ))
}

/// What stands above the pictures of a folded list: the way to the whole list and its search.
fn render_unfold(metrics: Metrics) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .h(metrics.sidebar_header_height())
        .flex()
        .items_center()
        .justify_center()
        .child(
            Button::new("unfold-chats")
                .accessibility_label(crate::tr!(SearchChats))
                .ghost()
                .tooltip(crate::tr!(SearchChats))
                .cursor_pointer()
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::app::FocusSearch), cx);
                })
                .map(|button| CommandButton {
                    id: "unfold-chats-press",
                    primary: false,
                    button,
                    icon: Icon::new(IconName::Search),
                    frame: metrics.icon_button(),
                    enabled: true,
                }),
        )
}

fn render_title_bar(
    destination: Destination,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let settings_entity = entity;

    div()
        .flex_shrink_0()
        .h(metrics.sidebar_header_height())
        .flex()
        .items_center()
        .justify_between()
        .pl(metrics.space_xl())
        .pr(metrics.space_lg())
        .child(
            div()
                .text_size(metrics.text_title())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(destination.label()),
        )
        .child(
            div()
                .flex()
                .gap(metrics.space_sm())
                .child(
                    // Filled, like WhatsApp's own: starting a conversation is
                    // the list's main action, not one tool among several.
                    Button::new("new-chat")
                        .accessibility_label(crate::tr!(StartNewConversation))
                        .primary()
                        .rounded_full()
                        .tooltip(format!(
                            "{} ({})",
                            crate::tr!(StartNewConversation),
                            if cfg!(target_os = "macos") {
                                "⌘N"
                            } else {
                                "Ctrl N"
                            }
                        ))
                        .cursor_pointer()
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(crate::app::forward::NewChat), cx);
                        })
                        .map(|button| CommandButton {
                            id: "new-chat-press",
                            primary: true,
                            button,
                            icon: Icon::new(IconName::Plus),
                            frame: metrics.icon_button(),
                            enabled: true,
                        }),
                )
                .child(
                    Button::new("open-settings")
                        .accessibility_label(crate::tr!(Settings))
                        .ghost()
                        .tooltip(crate::tr!(Settings))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            settings_entity.update(cx, |app, cx| app.open_settings(window, cx));
                        })
                        .map(|button| CommandButton {
                            id: "settings-press",
                            primary: false,
                            button,
                            icon: Icon::new(IconName::Settings),
                            frame: metrics.icon_button(),
                            enabled: true,
                        }),
                ),
        )
}

fn render_search(
    input: Entity<InputState>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .flex_shrink_0()
        .px(metrics.space_lg())
        .pb(metrics.space_md())
        .child(
            // The field keeps its own surface. `appearance(false)` used to
            // strip it, which left a search box that looked like a label until
            // the caret appeared in it.
            crate::components::text_field(&input)
                .rounded_full()
                .prefix(Icon::new(IconName::Search).text_color(cx.theme().muted_foreground))
                .suffix(
                    div()
                        .mr(metrics.space_md())
                        .px(metrics.space_xs())
                        .rounded(metrics.radius_md())
                        .bg(cx.theme().muted_foreground.opacity(0.09))
                        .font_features(crate::components::parts::tabular())
                        .text_size(metrics.text_meta())
                        .text_color(parts::faint(cx))
                        // Naming the shortcut is how anyone finds out it exists.
                        .child(if cfg!(target_os = "macos") {
                            "⌘K"
                        } else {
                            "Ctrl K"
                        }),
                )
                .cleanable(true),
        )
}

fn render_rows(
    props: &ChatListProps<'_>,
    scroll_handle: &VirtualListScrollHandle,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let rows = Arc::clone(&props.cache.rows);
    let selected = props.selected_jid.clone();
    let media = props.media.clone();
    let row_height = layout.chat_item_height() + metrics.chat_row_gap();

    // Row sizes are resolved geometry, so they have to be rebuilt whenever the
    // metrics behind them move — the cache keys on rem size and density for
    // exactly that reason. Kept between frames because they move rarely and
    // the vector is one entry per loaded conversation: rebuilt per frame, a
    // paged account allocated and filled thousands of identical entries to
    // draw a dozen rows, which is the opposite of what a virtual list is for.
    let item_sizes = row_sizes(rows.len(), layout.sidebar_width(), row_height);

    // A filter chip changes the whole list at once; it fades in rather than
    // swapping under the pointer. Keyed by filter, so new messages arriving
    // in the same list do not replay it.
    let fade_key = gpui::SharedString::from(format!(
        "chat-list-{:?}-{:?}",
        props.destination, props.filter
    ));
    let list = div().size_full().overflow_hidden().relative().map(|el| {
        if rows.is_empty() && layout.is_list_folded() {
            el
        } else if rows.is_empty() {
            el.child(render_empty(props, entity, metrics, cx))
        } else {
            el.child(
                v_virtual_list(props.rows.clone(), "chat-list", item_sizes, {
                    move |_, visible_range, _scroll_handle, cx| {
                        // The reader is near the end of what has been loaded,
                        // so there had better be more behind it. Asked from
                        // here because this closure is the one place that
                        // knows which rows are on screen; asking twice for the
                        // same page is what the paging state prevents.
                        if crate::app::nearing_end(visible_range.end, rows.len())
                            && entity.read(cx).has_more_chats(cx)
                        {
                            entity.update(cx, |app, cx| app.want_more_chats(cx));
                        }
                        // The list first has its first row built to measure it,
                        // which is not a look at the top of the list.
                        let measuring = visible_range == (0..1) && rows.len() > 1;
                        if !measuring && entity.read(cx).demands_new_avatars(&rows, &visible_range)
                        {
                            entity.update(cx, |app, cx| {
                                app.demand_avatars_for_visible_range(
                                    &rows,
                                    visible_range.clone(),
                                    cx,
                                )
                            });
                        }
                        visible_range
                            .map(|ix| {
                                let row = rows[ix].clone();
                                let is_selected = selected.as_deref() == Some(row.jid.as_str());
                                div()
                                    .pb(metrics.chat_row_gap())
                                    .px(metrics.space_md())
                                    .child(render_chat_item(
                                        row,
                                        is_selected,
                                        entity.clone(),
                                        layout,
                                        media.clone(),
                                        cx,
                                    ))
                            })
                            .collect()
                    }
                })
                .track_scroll(scroll_handle)
                .size_full(),
            )
            // The scrollbar belongs to the region that scrolls and sits at
            // its trailing edge, not inside the rows' padding — which is why
            // the rows carry their own `px` and the list itself runs to the
            // edge of the sidebar. Where the bar lands is the *handle's*
            // answer, not this overlay's: it paints over the bounds the scroll
            // handle reports, so the overlay only has to be there, and the
            // trailing edge comes from the list reaching one.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(Scrollbar::vertical(scroll_handle)),
            )
        }
    });
    crate::motion::fade_in(list, fade_key)
}

/// An empty list means different things depending on why it is empty, and the
/// way out differs with it.
fn render_empty(
    props: &ChatListProps<'_>,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    _cx: &App,
) -> impl IntoElement + use<> {
    let clear_entity = entity.clone();
    let reset_entity = entity;

    let empty = if props.loading {
        EmptyState::new(crate::tr!(Loading))
            .icon(IconName::Inbox)
            .description(crate::tr!(FetchingMoreConversations))
    } else if props.is_searching {
        EmptyState::new(crate::tr!(NoMatches))
            .icon(IconName::Search)
            .description(crate::tr!(NoConversationOrMessageMatchesYourSearch))
            .action(crate::tr!(ClearSearch), move |window, cx| {
                clear_entity.update(cx, |app, cx| app.clear_search(window, cx));
            })
    } else if props.destination == Destination::Chats && props.filter != ChatFilter::All {
        EmptyState::new(match props.filter {
            ChatFilter::Unread => crate::tr!(NothingUnread),
            ChatFilter::Groups => crate::tr!(NoGroups),
            ChatFilter::Personal => crate::tr!(NoPersonalChats),
            ChatFilter::Archived => crate::tr!(NoArchivedChats),
            ChatFilter::All => crate::tr!(NoChats),
        })
        .icon(IconName::Inbox)
        .description(crate::tr!(NothingHereUnderTheCurrentFilter))
        .action(crate::tr!(ShowAllChats), move |_window, cx| {
            reset_entity.update(cx, |app, cx| app.set_chat_filter(ChatFilter::All, cx));
        })
    } else {
        EmptyState::new(match props.destination {
            Destination::Channels => crate::tr!(NoChannelsYet),
            Destination::Communities => crate::tr!(NoCommunitiesYet),
            _ => crate::tr!(NoChatsYet),
        })
        .icon(IconName::Inbox)
        .description(match props.destination {
            Destination::Channels => crate::tr!(ChannelsYouFollowAppearHere),
            _ => crate::tr!(ConversationsAppearHereOnceYourPhoneFinishesSyncing),
        })
    };

    div()
        .size_full()
        .p(metrics.space_xl())
        .flex()
        .items_center()
        .justify_center()
        .child(empty.compact(true))
}

/// Messages from any chat that say what was searched for.
///
/// Above the chat rows, because a search for a word is more often a search
/// for something somebody said than for a chat with that word in its name,
/// and bounded so the matching chats below stay in reach.
fn render_message_hits(
    hits: &[crate::app::global_search::GlobalHit],
    loading: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let rows = hits.iter().map(|hit| {
        let entity = entity.clone();
        let jid = hit.chat_jid.clone();
        let id = hit.message_id.clone();
        let line = match &hit.sender {
            Some(sender) => format!("{sender}: {}", hit.snippet),
            None => hit.snippet.clone(),
        };
        div()
            .id(gpui::SharedString::from(format!(
                "hit-{}-{}",
                hit.chat_jid, hit.message_id
            )))
            .flex()
            .flex_col()
            .gap(metrics.space_xxs())
            .px(metrics.space_lg())
            .py(metrics.space_sm())
            .rounded(metrics.radius_md())
            .cursor_pointer()
            .hover(|row| row.bg(cx.theme().list_hover))
            .on_click(move |_, window, cx| {
                let (jid, id) = (jid.clone(), id.clone());
                entity.update(cx, |app, cx| app.open_search_hit(jid, id, window, cx));
            })
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap(metrics.space_sm())
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(metrics.text_secondary())
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .child(hit.chat_name.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(metrics.text_meta())
                            .text_color(cx.theme().muted_foreground)
                            .child(hit.when.clone()),
                    ),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().muted_foreground)
                    .child(line),
            )
    });
    div()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .pb(metrics.space_sm())
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex()
                .items_center()
                .gap(metrics.space_sm())
                .px(metrics.space_xl())
                .py(metrics.space_xs())
                .text_size(metrics.text_micro())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(if loading && hits.is_empty() {
                    crate::tr!(SearchingAllChats).to_owned()
                } else {
                    crate::tr!(found_in_all_chats, hits.len())
                }),
        )
        .child(
            div()
                .id("message-hits")
                .max_h(metrics.space_xxxl() * 9.0)
                .overflow_y_scroll()
                .px(metrics.space_sm())
                .children(rows),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn the_space_toggle_binding_excludes_the_search_input_context() {
        let predicate = gpui::KeyBindingContextPredicate::parse("ChatList && !Input")
            .expect("valid list-only key context");
        let list = gpui::KeyContext::try_from("ChatList").expect("chat-list context");
        let input = gpui::KeyContext::try_from("Input").expect("input context");

        assert!(predicate.depth_of(std::slice::from_ref(&list)).is_some());
        assert!(predicate.depth_of(&[list, input]).is_none());
    }

    /// One entry per loaded conversation, rebuilt for every frame that draws
    /// a dozen rows. The sizes move when the geometry does and not otherwise.
    #[test]
    fn the_row_sizes_are_built_once_per_geometry() {
        let first = row_sizes(2000, px(320.0), px(64.0));
        let again = row_sizes(2000, px(320.0), px(64.0));
        assert!(
            Rc::ptr_eq(&first, &again),
            "the same list, the same frame's worth of geometry"
        );
        assert_eq!(first.len(), 2000);

        let wider = row_sizes(2000, px(400.0), px(64.0));
        assert!(!Rc::ptr_eq(&first, &wider), "a resize rebuilds them");
        let fewer = row_sizes(1999, px(400.0), px(64.0));
        assert!(!Rc::ptr_eq(&wider, &fewer), "and so does a row leaving");
    }
}
