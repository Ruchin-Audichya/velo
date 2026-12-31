//! The window's destinations.
//!
//! Chats, Status, Channels and Communities share the same navigation on both targets.
//!
//! One list of destinations, drawn along whichever axis there is room for: a
//! strip down the side of a window, a bar across the foot of a phone. The
//! axis follows the responsive layout.
//!
//! On a desktop the strip has two widths. Compact is icons on 44-point
//! targets, each with its tooltip; expanded adds the label and the unread
//! count beside each icon. The button at the top of the strip and Ctrl+B
//! switch between them, and the choice is remembered in the theme file.

mod accounts;

use gpui::prelude::*;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_component::{Icon, IconName, Selectable as _};

use crate::app::{Destination, WhatsAppApp};
use crate::components::count_badge::{Waiting, count_beside_label, count_on_corner};
use crate::components::parts;
use crate::responsive::ResponsiveLayout;
use crate::theme::{Metrics, material};

/// A full-window screen the rail opens over the destinations.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RailScreen {
    Calls,
    Files,
}

/// How one rail item is drawn: the facts the two widths share.
struct Item {
    id: SharedString,
    icon: Icon,
    label: &'static str,
    selected: bool,
    badge: Waiting,
}

#[allow(clippy::too_many_arguments)]
pub fn render_nav_rail(
    current: Destination,
    // Calls or Files when one of them is on screen. Then it, and not the
    // destination underneath, is what the rail shows as selected.
    screen: Option<RailScreen>,
    unread: [Waiting; 4],
    // Who is signed in, drawn as the photo at the foot of the strip — the
    // way into your profile and Settings, as in the desktop messengers.
    account: Option<crate::components::AccountSummary>,
    // Every account, once there is more than one: then each has a tile of its
    // own there, and the others' switch to them.
    accounts: Vec<crate::app::AccountRow>,
    // Whether the list shows all of them together, where it can.
    all_accounts: Option<bool>,
    // Whether an account can be added from here, and whether one is being.
    add_account: Option<bool>,
    // A newer Velo, when one is out: drawn above Settings until installed.
    update: &crate::updates::UpdateState,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();
    let update_entity = entity.clone();
    let is_mobile = layout.is_mobile();
    let account = account.filter(|_| is_mobile || accounts.is_empty());
    let expanded = layout.rail_expanded();
    // A phone's tab bar is sized by the finger; a desktop strip by its own
    // rail target, roomier than a header icon because it is how every screen
    // is reached.
    // The seven places and Settings, and what else stands at the foot.
    let items = 8
        + usize::from(account.is_some())
        + if is_mobile {
            0
        } else {
            // The way to support Velo is one more.
            1 + accounts.len()
                + usize::from(all_accounts.is_some() && !accounts.is_empty())
                + usize::from(add_account.is_some())
        }
        + usize::from(update.offered().is_some())
        + usize::from(update.progress().is_some());
    let gap = if is_mobile {
        layout.tab_gap()
    } else {
        // And the button at the head.
        layout.rail_gap(items + 1)
    };
    let target = if is_mobile {
        layout.tab_target(items)
    } else {
        metrics.rail_target()
    };
    let thickness = if is_mobile {
        target + metrics.space_lg()
    } else {
        layout.rail_strip_width()
    };

    let surface = crate::theme::material::panel_in(
        crate::theme::material::Area::Frame,
        cx,
        cx.theme().sidebar,
    );
    let base = div()
        .id("navigation-rail")
        .debug_selector(|| "navigation-rail".into())
        .tab_group()
        .flex_shrink_0()
        .flex()
        .gap(gap)
        .relative()
        .border_color(cx.theme().border);

    let base = if is_mobile {
        // A phone's tab bar spans the foot, so its items spread across it.
        base.w_full()
            .h(thickness)
            .flex_row()
            .items_center()
            .justify_center()
            .border_t_1()
            .bg(surface)
    } else {
        // A strip beside a list starts where the list starts. Centred down the
        // window, icons float in the middle of nothing and line up with no
        // part of what they switch between.
        base.h_full()
            .w(thickness)
            .overflow_hidden()
            .flex_col()
            .gap_0()
            .py(metrics.space_sm())
    };
    // The rail's own margin is inside its parts, because the one that scrolls
    // cuts at its edges and the numbers reach into the margin.
    let part = |id: &'static str| {
        div()
            .id(id)
            .flex()
            .flex_col()
            .gap(gap)
            .px(metrics.space_sm())
            // Anchor the icon column while the rail changes width. Centering
            // in the animated width sent every control sideways on collapse.
            .when(expanded, |el| el.items_stretch())
            .when(!expanded, |el| el.items_start())
            .overflow_y_scroll()
    };

    let toggle_entity = entity.clone();
    let files_entity = entity.clone();
    let calls_entity = entity.clone();
    let settings_entity = entity.clone();
    let labs_entity = entity.clone();
    let support_entity = entity.clone();
    let profile_entity = entity.clone();

    let destinations = Destination::ALL
        .into_iter()
        .zip(unread)
        .map(|(destination, badge)| {
            let entity = entity.clone();
            render_item(
                Item {
                    id: destination.id().into(),
                    icon: destination_icon(destination),
                    label: destination.label(),
                    selected: screen.is_none() && destination == current,
                    badge,
                },
                target,
                expanded,
                metrics,
                cx,
                move |window, cx| {
                    entity.update(cx, |app, cx| app.set_destination(destination, window, cx));
                },
            )
        })
        .collect::<Vec<_>>();

    let (places, strip) = if is_mobile {
        (base, None)
    } else {
        // Expand or collapse, at the head of the strip.
        let toggle = div()
            .flex()
            .flex_shrink_0()
            .size(target)
            .ml(metrics.space_sm())
            .items_center()
            .justify_center()
            .child(
                Button::new("nav-expand")
                    .ghost()
                    .icon(if expanded {
                        IconName::PanelLeftClose
                    } else {
                        IconName::PanelLeftOpen
                    })
                    .tooltip(if expanded {
                        crate::tr!(CollapseSidebar)
                    } else {
                        crate::tr!(ExpandSidebar)
                    })
                    .accessibility_label(crate::tr!(KeySidebar))
                    .size(metrics.icon_button())
                    .on_click(move |_, _, cx| {
                        toggle_entity.update(cx, |app, cx| app.toggle_rail(cx));
                    }),
            );
        // At least as much above the first place as its number rises.
        let places = part("nav-places")
            .flex_1()
            .min_h_0()
            .pt(gap.max(metrics.space_xs()));
        (places, Some(base.child(toggle)))
    };
    let places = places
        .children(destinations)
        .child(render_item(
            Item {
                id: "nav-calls".into(),
                icon: crate::components::ProductIcon::Phone.into(),
                label: crate::tr!(LabsCalls),
                selected: screen == Some(RailScreen::Calls),
                badge: Waiting::default(),
            },
            target,
            expanded,
            metrics,
            cx,
            move |_, cx| calls_entity.update(cx, |app, cx| app.open_call_history(cx)),
        ))
        .child(render_item(
            Item {
                id: "nav-files".into(),
                icon: crate::components::ProductIcon::FileText.into(),
                label: crate::tr!(NavFiles),
                selected: screen == Some(RailScreen::Files),
                badge: Waiting::default(),
            },
            target,
            expanded,
            metrics,
            cx,
            move |_, cx| {
                files_entity.update(cx, |app, cx| {
                    // One screen at a time: Files replaces Calls.
                    app.calls_open = false;
                    app.files_open = true;
                    if let Some(view) = &app.files_view {
                        view.update(cx, |view, cx| view.refresh(cx));
                    }
                    cx.notify();
                });
            },
        ))
        .child(render_item(
            Item {
                id: "nav-labs".into(),
                icon: crate::components::ProductIcon::Flask.into(),
                label: "Velo Labs",
                selected: false,
                badge: Waiting::default(),
            },
            target,
            expanded,
            metrics,
            cx,
            move |window, cx| {
                labs_entity.update(cx, |app, cx| {
                    app.open_settings(window, cx);
                    app.set_settings_section(crate::app::SettingsSection::Labs, cx);
                });
            },
        ));
    // Settings and your photo sit at the foot of the strip, apart from the
    // places you go between: they are about you, not about a conversation. They
    // stay there while the places scroll.
    let (foot, strip) = match strip {
        None => (places, None),
        Some(strip) => (
            part("nav-foot")
                .flex_shrink_0()
                .max_h(gpui::relative(0.6))
                .pt(gap),
            Some(strip.child(places)),
        ),
    };
    let foot = foot
        .when_some(update.offered(), |rail, version| {
            rail.child(crate::motion::pop_in(
                div().child(render_item(
                    Item {
                        id: "nav-update".into(),
                        icon: IconName::ArrowDown.into(),
                        label: crate::tr!(NavUpdate),
                        selected: true,
                        badge: Waiting::default(),
                    },
                    target,
                    expanded,
                    metrics,
                    cx,
                    move |_, cx| update_entity.update(cx, |app, cx| app.install_update(cx)),
                )),
                gpui::ElementId::Name(format!("nav-update-{version}").into()),
            ))
        })
        .when_some(update.progress(), |rail, progress| {
            let label = progress.label();
            let action = if progress.verifying {
                crate::tr!(NavVerifying)
            } else {
                crate::tr!(NavDownloading)
            };
            let ring = match progress.percent() {
                Some(percent) if !progress.verifying => {
                    gpui_component::progress::ProgressCircle::new("update-ring")
                        .value(percent as f32)
                        .accessibility_label(label.clone())
                        .color(cx.theme().primary)
                        .size(metrics.rail_icon())
                        .into_any_element()
                }
                _ => parts::transfer_ring("update-activity".into(), cx),
            };
            let app = entity.clone();
            rail.child(
                Button::new("nav-update-progress")
                    .ghost()
                    .h(target)
                    .w(target)
                    .rounded_full()
                    .accessibility_label(label.clone())
                    .tooltip(label)
                    .child(ring)
                    .when(expanded, |button| {
                        let button = button.w_full().justify_start();
                        button.gap(gap).child(action)
                    })
                    .on_click(move |_, window, cx| {
                        app.update(cx, |app, cx| {
                            app.open_settings(window, cx);
                            app.set_settings_section(crate::app::SettingsSection::Updates, cx);
                        });
                    }),
            )
        })
        // A quiet way to help, once, where it is out of the way. It never
        // counts, moves or asks.
        .when(!is_mobile, |el| {
            el.child(render_item(
                Item {
                    id: "nav-support".into(),
                    icon: crate::components::ProductIcon::Heart.into(),
                    label: crate::tr!(SupportVelo),
                    selected: false,
                    badge: Waiting::default(),
                },
                target,
                expanded,
                metrics,
                cx,
                move |window, cx| {
                    support_entity.update(cx, |app, cx| {
                        app.open_settings(window, cx);
                        app.set_settings_section(crate::app::SettingsSection::About, cx);
                    });
                },
            ))
        })
        .child(render_item(
            Item {
                id: "nav-settings".into(),
                icon: IconName::Settings.into(),
                label: crate::tr!(Settings),
                selected: false,
                badge: Waiting::default(),
            },
            target,
            expanded,
            metrics,
            cx,
            move |window, cx| settings_entity.update(cx, |app, cx| app.open_settings(window, cx)),
        ))
        .when(!is_mobile && !accounts.is_empty(), |rail| {
            rail.children(accounts::render(
                &accounts,
                all_accounts,
                target,
                expanded,
                metrics,
                &entity,
                cx,
            ))
        })
        .children(account.map(|account| {
            // Nearly the whole target, on a rounded tile of its own: at the
            // old size the photo read as an icon among icons, not as you.
            let photo =
                crate::components::Avatar::new(account.name.clone(), &account.name, target * 0.82)
                    .picture(account.avatar_key.clone(), None)
                    .on(cx.theme().secondary);
            div()
                .id("nav-profile")
                .flex()
                .items_center()
                .gap(metrics.space_md())
                .p(metrics.space_xxs())
                .rounded(metrics.radius_lg())
                .bg(cx.theme().secondary)
                .cursor_pointer()
                .hover(|style| style.bg(cx.theme().list_hover))
                .when(!expanded, |el| el.justify_center().size(target))
                .child(photo)
                .when(expanded, |el| {
                    el.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                parts::one_line()
                                    .text_size(metrics.text_body())
                                    .text_color(cx.theme().foreground)
                                    .child(account.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(metrics.text_micro())
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(crate::tr!(ProfileAndAccount)),
                            ),
                    )
                })
                .on_click(move |_, window, cx| {
                    profile_entity.update(cx, |app, cx| {
                        app.open_settings(window, cx);
                        app.set_settings_section(crate::app::SettingsSection::Account, cx);
                    })
                })
        }))
        .children(add_account.filter(|_| !is_mobile).map(|adding| {
            accounts::render_add(adding, target, expanded, metrics, entity.clone(), cx)
        }));
    match strip {
        None => foot.into_any_element(),
        Some(strip) => crate::components::window_frame::rail_capsule(strip.child(foot), layout, cx)
            .into_any_element(),
    }
}

fn destination_icon(destination: Destination) -> Icon {
    match destination {
        Destination::Chats => crate::components::ProductIcon::MessageSquare.into(),
        Destination::Status => crate::components::ProductIcon::CircleDashed.into(),
        Destination::Channels => crate::components::ProductIcon::Channels.into(),
        Destination::Communities => crate::components::ProductIcon::Users.into(),
    }
}

/// One rail item: a destination, Calls, Files or Settings.
///
/// A `Button`, because these need keyboard activation and the theme's focus
/// ring; it is the only route to each screen. The selected one has its icon in
/// the accent on a soft tint of it, which leaves the solid accent to the
/// numbers.
fn render_item(
    item: Item,
    target: gpui::Pixels,
    expanded: bool,
    metrics: Metrics,
    cx: &App,
    on_click: impl Fn(&mut gpui::Window, &mut App) + 'static,
) -> gpui::AnyElement {
    let Item {
        id,
        icon,
        label,
        selected,
        badge,
    } = item;
    let ink = if selected {
        cx.theme().primary
    } else {
        parts::subtle(cx)
    };
    let badge_id = id.clone();
    let hover = material::rail_hovered(cx);
    let icon = icon.size(metrics.rail_icon());
    let glyph = div()
        .relative()
        .flex_shrink_0()
        .child(icon.clone().text_color(ink))
        // The same in the ink of the text, once the pointer is on the item.
        .when(!selected, |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(0.)
                    .group_hover(id.clone(), |style| style.opacity(1.))
                    .child(icon.text_color(cx.theme().foreground)),
            )
        });
    let mut button = Button::new(id.clone())
        .custom(
            ButtonCustomVariant::new(cx)
                .foreground(ink)
                .hover(hover)
                .active(hover),
        )
        .selected(selected)
        .toggled(selected)
        .accessibility_id(id.clone())
        .accessibility_label(label)
        .debug_selector({
            let id = id.clone();
            move || id.to_string()
        })
        .relative()
        .h(target)
        .flex()
        .items_center()
        .rounded_full()
        .when(selected, |el| el.bg(material::rail_selected(cx)))
        .cursor_pointer()
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(glyph);
    #[cfg(test)]
    if id == Destination::Communities.id()
        && let Some(probe) = cx.try_global::<crate::app::RailProbe>()
    {
        button = button.track_focus(&probe.0);
    }
    if expanded {
        button = button
            .w_full()
            .justify_start()
            .gap(metrics.space_md())
            .pl((target - metrics.rail_icon()) * 0.5)
            .pr(metrics.space_lg())
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(metrics.text_body())
                    .text_color(if selected { cx.theme().foreground } else { ink })
                    .when(selected, |el| el.font_weight(gpui::FontWeight::SEMIBOLD))
                    .child(label),
            )
            .when(badge.count > 0, |el| {
                el.child(count_beside_label(&badge_id, badge, cx))
            });
    } else {
        button = button.w(target).justify_center().tooltip(label);
    }

    div()
        .relative()
        .flex_shrink_0()
        .when(!expanded, |el| el.size(target))
        .group(badge_id.clone())
        .child(button)
        .when(!expanded && badge.count > 0, |el| {
            el.child(count_on_corner(&badge_id, badge, target, cx))
        })
        .into_any_element()
}
