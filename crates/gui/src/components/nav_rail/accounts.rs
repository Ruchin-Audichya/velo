//! The accounts at the foot of the rail, once there is more than one, and the
//! button that links another.

use gpui_component::Disableable as _;

use super::*;

/// All of them, then each: with the plus after them, the order of the
/// switchers people know, where the plus ends the list it adds to.
pub(super) fn render(
    accounts: &[crate::app::AccountRow],
    // Whether the list shows all of them together, where it can.
    all: Option<bool>,
    target: gpui::Pixels,
    expanded: bool,
    metrics: Metrics,
    entity: &Entity<WhatsAppApp>,
    cx: &App,
) -> Vec<gpui::AnyElement> {
    let line = div()
        .h(gpui::px(1.))
        .w(target * 0.72)
        .ml(target * 0.14)
        .my(metrics.space_sm())
        .flex_shrink_0()
        .bg(cx.theme().muted_foreground.opacity(0.3));
    let mut tiles = vec![line.into_any_element()];
    if let Some(shown) = all {
        tiles.push(
            render_all_accounts(
                accounts,
                shown,
                target,
                expanded,
                metrics,
                entity.clone(),
                cx,
            )
            .into_any_element(),
        );
    }
    tiles.extend(accounts.iter().enumerate().map(|(place, row)| {
        render_account(
            row,
            place,
            all == Some(true),
            target,
            expanded,
            metrics,
            entity.clone(),
            cx,
        )
        .into_any_element()
    }));
    tiles
}

/// Every account's chats in one list: the first two pictures overlapping, so
/// the button shows what it gathers.
fn render_all_accounts(
    accounts: &[crate::app::AccountRow],
    shown: bool,
    target: gpui::Pixels,
    expanded: bool,
    metrics: Metrics,
    entity: Entity<WhatsAppApp>,
    cx: &App,
) -> impl IntoElement + use<> {
    let ground = if shown {
        cx.theme().secondary
    } else {
        cx.theme().background
    };
    let (circle, face) = (target * 0.88, target * 0.48);
    let pair = div()
        .relative()
        .size(circle)
        .flex_shrink_0()
        .rounded_full()
        .border_2()
        .border_color(if shown {
            cx.theme().primary
        } else {
            cx.theme().transparent
        })
        .children(accounts.iter().take(2).enumerate().map(|(place, row)| {
            // The second in front, set off by a ring of what is behind it.
            let at = target * if place == 0 { 0.05 } else { 0.25 };
            div()
                .absolute()
                .left(at)
                .top(at)
                .rounded_full()
                .when(place > 0, |el| {
                    el.border_2().border_color(ground).bg(ground)
                })
                .child(crate::components::AccountFace::new(row, face, cx))
        }));
    let button = Button::new("all-accounts")
        .ghost()
        .selected(shown)
        .toggled(shown)
        .accessibility_id("all-accounts")
        .accessibility_label(crate::tr!(AllAccounts))
        .debug_selector(|| "all-accounts".into())
        .h(target)
        .flex()
        .items_center()
        .rounded(metrics.radius_lg())
        .when(shown, |el| el.bg(ground))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            entity.update(cx, |app, cx| app.show_all_accounts(window, cx));
        })
        .child(pair);
    if expanded {
        button
            .w_full()
            .justify_start()
            .gap(metrics.space_sm())
            .px(metrics.space_xs())
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(metrics.text_body())
                    .text_color(if shown {
                        cx.theme().foreground
                    } else {
                        parts::subtle(cx)
                    })
                    .child(crate::tr!(AllAccounts)),
            )
    } else {
        button
            .w(target)
            .justify_center()
            .px_0()
            .tooltip(crate::tr!(AllAccounts))
    }
}

/// Link one more account, below the ones there are.
pub(super) fn render_add(
    adding: bool,
    target: gpui::Pixels,
    expanded: bool,
    metrics: Metrics,
    entity: Entity<WhatsAppApp>,
    cx: &App,
) -> impl IntoElement + use<> {
    let circle = div()
        .size(target * 0.72)
        .flex_shrink_0()
        .rounded_full()
        .border_1()
        .border_dashed()
        .border_color(cx.theme().muted_foreground.opacity(0.6))
        .flex()
        .items_center()
        .justify_center()
        .text_color(cx.theme().muted_foreground)
        .child(gpui_component::Icon::new(gpui_component::IconName::Plus));
    let button = Button::new("rail-add-account")
        .ghost()
        .disabled(adding)
        .accessibility_label(crate::tr!(AddAccount))
        .debug_selector(|| "rail-add-account".into())
        .h(target)
        .flex()
        .items_center()
        .rounded(metrics.radius_lg())
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            entity.update(cx, |app, cx| app.request_new_account(window, cx));
        })
        .child(circle);
    if expanded {
        button
            .w_full()
            .justify_start()
            .gap(metrics.space_sm())
            .px(metrics.space_sm())
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(metrics.text_body())
                    .text_color(parts::subtle(cx))
                    .child(crate::tr!(AddAccount)),
            )
    } else {
        button
            .w(target)
            .justify_center()
            .px_0()
            .tooltip(crate::tr!(AddAccount))
    }
}

/// One of several accounts: who it is, and what is waiting there.
///
/// The one shown keeps a filled tile and a ring, and opens its settings as the
/// single photo does; any other switches to it. The order never changes, so
/// each stays where the hand expects it.
#[allow(clippy::too_many_arguments)]
fn render_account(
    row: &crate::app::AccountRow,
    place: usize,
    all: bool,
    target: gpui::Pixels,
    expanded: bool,
    metrics: Metrics,
    entity: Entity<WhatsAppApp>,
    cx: &App,
) -> impl IntoElement + use<> {
    let (id, shown) = (row.id, row.shown && !all);
    let key: SharedString = format!("account-{}", id.get()).into();
    let unread = if row.shown { 0 } else { row.unread as usize };
    let waiting = Waiting {
        count: unread,
        muted: false,
    };
    let tooltip = if shown || place >= crate::app::accounts::ACCOUNT_KEYS {
        row.name.clone()
    } else {
        let command = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl+"
        };
        format!("{} ({command}{})", row.name, place + 1)
    };
    let mut label = row.name.clone();
    if unread > 0 {
        label = format!("{label}, {}", crate::tr!(unread_messages, unread));
    }
    let face = div()
        .flex_shrink_0()
        .rounded_full()
        .border_2()
        .border_color(if shown {
            cx.theme().primary
        } else {
            cx.theme().transparent
        })
        .p(metrics.space_xxs())
        .child(crate::components::AccountFace::new(row, target * 0.76, cx));
    let button = Button::new(key.clone())
        .ghost()
        .selected(shown)
        .toggled(shown)
        .accessibility_id(key.clone())
        .accessibility_label(label)
        .debug_selector({
            let key = key.clone();
            move || key.to_string()
        })
        .h(target)
        .flex()
        .items_center()
        .rounded(metrics.radius_lg())
        .when(shown, |el| el.bg(cx.theme().secondary))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            entity.update(cx, |app, cx| {
                if shown {
                    app.open_settings(window, cx);
                    app.set_settings_section(crate::app::SettingsSection::Account, cx);
                } else {
                    app.show_account(id, window, cx);
                }
            });
        })
        .child(face)
        .map(|button| {
            if expanded {
                button
                    .w_full()
                    .justify_start()
                    .gap(metrics.space_sm())
                    .px(metrics.space_xs())
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(metrics.text_body())
                            .text_color(if shown {
                                cx.theme().foreground
                            } else {
                                parts::subtle(cx)
                            })
                            .child(row.name.clone()),
                    )
                    .when(unread > 0, |el| {
                        el.child(count_beside_label(&key, waiting, cx))
                    })
            } else {
                button.w(target).justify_center().px_0().tooltip(tooltip)
            }
        });
    div()
        .relative()
        .flex_shrink_0()
        .when(!expanded, |el| el.size(target))
        .child(button)
        .when(!expanded && unread > 0, |el| {
            el.child(count_on_corner(&key, waiting, target, cx))
        })
}
