//! The top of the list of Chats: the title with search and new chat, and the
//! filters that choose which chats are listed.
//!
//! The search takes the title's place and nothing below it moves.

use gpui::{
    App, Entity, FocusHandle, FontWeight, IntoElement, ParentElement, Role, Styled, div, prelude::*,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{InputState, MoveDown};
use gpui_component::{ActiveTheme as _, Icon, IconName};

use super::filters::render_filters;
use crate::app::{ChatFilter, WhatsAppApp};
use crate::components::ProductIcon;
use crate::responsive::ResponsiveLayout;
use crate::theme::Metrics;

const EDGE: f32 = 14.;
const TITLE_LINE: f32 = 60.;
pub(super) struct TopProps<'a> {
    pub filter: ChatFilter,
    pub unread: usize,
    pub input: Option<&'a Entity<InputState>>,
    pub search_open: bool,
    pub magnifier: &'a FocusHandle,
}

pub(super) fn render_top(
    props: TopProps<'_>,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();
    let line = match props.input.filter(|_| props.search_open) {
        Some(input) => crate::motion::swap_in(
            search_line(input, entity.clone(), metrics, cx),
            "chats-search",
        )
        .into_any_element(),
        None => crate::motion::swap_in(
            title_line(props.magnifier, entity.clone(), metrics, cx),
            "chats-title",
        )
        .into_any_element(),
    };
    div()
        .debug_selector(|| "chats-top".into())
        .flex_shrink_0()
        .flex()
        .flex_col()
        .pt(metrics.scaled(8.))
        .child(
            div()
                .pl(metrics.space_md())
                .when(layout.is_mobile(), |el| el.pr(metrics.space_md()))
                .child(line),
        )
        .child(render_filters(
            props.filter,
            props.unread,
            entity,
            metrics,
            cx,
        ))
}

fn icon_cell(id: &'static str, icon: Icon, label: &'static str, metrics: Metrics) -> Button {
    Button::new(id)
        .ghost()
        .accessibility_label(label)
        .cursor_pointer()
        .w(metrics.scaled(36.))
        .h(metrics.scaled(40.))
        .p_0()
        .child(icon.size(metrics.scaled(20.)))
}

fn shortcut(label: &str, mac: &str, other: &str) -> String {
    format!(
        "{label} ({})",
        if cfg!(target_os = "macos") {
            mac
        } else {
            other
        }
    )
}

fn title_line(
    magnifier: &FocusHandle,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> gpui::Div {
    let title = crate::tr!(Chats);
    div()
        .h(metrics.scaled(TITLE_LINE))
        .pl(metrics.scaled(EDGE))
        .pr(metrics.scaled(EDGE))
        .flex()
        .items_center()
        .child(
            div()
                .id("chats-title-text")
                .debug_selector(|| "chats-title".into())
                .role(Role::Heading)
                .aria_label(title)
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(metrics.scaled(24.))
                .font_weight(FontWeight::BOLD)
                .text_color(cx.theme().foreground)
                .child(title),
        )
        .child(
            icon_cell(
                "chats-search",
                IconName::Search.into(),
                crate::tr!(SearchChats),
                metrics,
            )
            .debug_selector(|| "chats-search".into())
            .track_focus(magnifier)
            .tooltip(shortcut(crate::tr!(SearchChats), "⌘K", "Ctrl K"))
            .on_click(move |_, window, cx| {
                entity.update(cx, |app, cx| app.focus_search(window, cx));
            }),
        )
        .child(
            icon_cell(
                "new-chat",
                ProductIcon::SquarePen.into(),
                crate::tr!(StartNewConversation),
                metrics,
            )
            .debug_selector(|| "new-chat".into())
            .tooltip(shortcut(crate::tr!(StartNewConversation), "⌘N", "Ctrl N"))
            .on_click(|_, window, cx| {
                window.dispatch_action(Box::new(crate::app::forward::NewChat), cx);
            }),
        )
}

fn search_line(
    input: &Entity<InputState>,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> gpui::Div {
    let down = entity.clone();
    div()
        .debug_selector(|| "chats-search-line".into())
        .relative()
        .h(metrics.scaled(TITLE_LINE))
        .pl(metrics.scaled(EDGE))
        .pr(metrics.scaled(EDGE))
        .flex()
        .items_center()
        .child(
            Icon::from(IconName::Search)
                .size(metrics.scaled(20.))
                .flex_shrink_0()
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .ml(metrics.scaled(12.))
                // One line has no way down, so it leads into the list.
                .capture_action(move |_: &MoveDown, window, cx| {
                    cx.stop_propagation();
                    down.update(cx, |app, cx| app.chat_search_to_list(window, cx));
                })
                .child(
                    crate::components::text_field(input)
                        .appearance(false)
                        .px_0()
                        .text_size(metrics.scaled(15.)),
                ),
        )
        .child(
            icon_cell(
                "chats-search-close",
                IconName::Close.into(),
                crate::tr!(CloseSearch),
                metrics,
            )
            .debug_selector(|| "chats-search-close".into())
            .tooltip(crate::tr!(CloseSearch))
            .on_click(move |_, window, cx| {
                entity.update(cx, |app, cx| app.close_chat_search(window, cx));
            }),
        )
        .child(
            div()
                .absolute()
                .left(metrics.scaled(EDGE))
                .right(metrics.scaled(EDGE))
                .bottom(metrics.scaled(6.))
                .h(metrics.scaled(1.5))
                .bg(cx.theme().primary),
        )
}
