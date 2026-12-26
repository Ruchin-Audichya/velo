//! Reactions, and the hover actions on a bubble.

use crate::theme::liquid_glass::{self, Surface};
use std::collections::HashMap;

use gpui::{
    Animation, AnimationExt as _, App, Entity, InteractiveElement as _, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::ButtonVariants as _;
use gpui_component::{Icon, IconName, Sizable as _};

use crate::app::reactors::{ReactionFace, ReactorsCard};
use crate::app::{BubbleIds, WhatsAppApp};
use crate::components::{Avatar, ProductIcon, parts};
use crate::theme::Metrics;

/// The reaction chips hanging off a bubble's lower edge.
///
/// Outside the bubble rather than in it: a reaction is something other people
/// added to the message, and drawing it inside makes it read as part of what
/// the author wrote. The overlap is what ties it back to its bubble.
#[allow(clippy::too_many_arguments)]
pub fn render_reactions_with_total(
    reactions: HashMap<String, Vec<String>>,
    is_from_me: bool,
    show_total: bool,
    mut faces: HashMap<String, Vec<ReactionFace>>,
    chat_jid: &SharedString,
    message_id: &str,
    max_width: gpui::Pixels,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let total: usize = reactions.values().map(Vec::len).sum();
    let sorted = crate::app::reactors::by_count(reactions);
    let ground = cx.theme().secondary;

    div()
        .flex()
        .flex_wrap()
        .max_w(max_width)
        .gap(metrics.space_xs())
        .mt(-metrics.reaction_overlap())
        .px(metrics.space_md())
        .map(|el| {
            if is_from_me {
                el.justify_end()
            } else {
                el.justify_start()
            }
        })
        .when(show_total && total > 0, |el| {
            el.child(
                div()
                    .font_features(crate::components::parts::tabular())
                    .text_size(metrics.text_micro())
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::tr!(channel_reaction_total, total)),
            )
        })
        .children(
            sorted
                .into_iter()
                .enumerate()
                .map(|(index, (emoji, senders))| {
                    let count = senders.len();
                    let faces = faces.remove(&emoji).unwrap_or_default();
                    let shown = faces.len();
                    let emoji: SharedString = emoji.into();
                    let toggle_emoji = emoji.to_string();
                    let toggle_id = message_id.to_string();
                    let toggle_entity = entity.clone();
                    let selector = format!("reaction-chip-{message_id}-{index}");
                    let chip = div()
                        .id(SharedString::from(selector.clone()))
                        .debug_selector(move || selector)
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .h(metrics.reaction_height())
                        .gap(metrics.space_xs())
                        .px(metrics.space_sm())
                        .rounded_full()
                        .bg(ground)
                        .border_1()
                        .border_color(cx.theme().border)
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            toggle_entity.update(cx, |app, cx| {
                                app.toggle_reaction(&toggle_id, &toggle_emoji, window, cx)
                            });
                        })
                        .child(
                            // The text of a reaction comes from the network,
                            // and one that is no emoji is drawn as it is.
                            div()
                                .max_w(metrics.touch_target() * 2.0)
                                .truncate()
                                .line_height(gpui::relative(1.0))
                                .child(crate::components::emoji_art::symbol(
                                    &emoji,
                                    metrics.reaction_emoji(),
                                )),
                        )
                        .when(shown > 0, |el| {
                            el.child(div().flex().items_center().children(
                                faces.into_iter().enumerate().map(|(place, face)| {
                                    // Overlapping, each ringed in the chip's colour.
                                    div()
                                        .when(place > 0, |el| el.ml(-metrics.space_sm()))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(ground)
                                        .bg(ground)
                                        .child(
                                            Avatar::new(face.jid, "", metrics.reaction_avatar())
                                                .picture(face.picture, None),
                                        )
                                }),
                            ))
                        })
                        // The pictures are the count until there are more
                        // people than pictures. A channel names nobody: there
                        // the number is all there is.
                        .when(count > shown.max(1) || (shown == 0 && show_total), |el| {
                            el.child(
                                div()
                                    .font_features(crate::components::parts::tabular())
                                    .text_size(metrics.text_micro())
                                    .text_color(cx.theme().muted_foreground)
                                    .child(if shown == 0 {
                                        count.to_string()
                                    } else {
                                        format!("+{}", count - shown)
                                    }),
                            )
                        });
                    chip.when(shown > 0, |el| {
                        let app = entity.clone();
                        let chat = chat_jid.clone();
                        let message = SharedString::from(message_id.to_owned());
                        el.tooltip_show_delay(HOVER_DELAY).tooltip(move |_, cx| {
                            ReactorsCard::build(
                                app.clone(),
                                chat.clone(),
                                message.clone(),
                                emoji.clone(),
                                cx,
                            )
                        })
                    })
                }),
        )
}

/// The quick-react strip drawn under a bubble while it is open.
///
/// Inline rather than a popup: the timeline already moves rows for content,
/// and a surface positioned against the bubble would need an anchor the
/// virtual list does not give back. One tap sends — or takes back, when it
/// names the reaction already drawn as ours.
///
/// It springs open the way the phone's does: the strip rises in, then each
/// emoji pops up a beat after the one before it, overshooting a little and
/// settling. Every emoji sits in a fixed cell, so only paint moves and the
/// row's height never changes while it plays — the virtual list measures
/// rows, and a row that grew mid-animation would jolt the timeline.
pub fn render_reaction_picker(
    message_id: &str,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let cell = metrics.touch_target() * 0.75;
    let strip =
        div()
            .flex()
            .gap(metrics.space_xxs())
            .items_center()
            .px(metrics.space_xs())
            .py(metrics.space_xxs())
            .mt(metrics.space_xs())
            .rounded_full()
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_md()
            .map(|el| liquid_glass::glass_panel(el, Surface::Popover, cx))
            .children(WhatsAppApp::QUICK_REACTIONS.into_iter().enumerate().map(
                |(index, emoji)| {
                    let picker_entity = entity.clone();
                    let picker_id = message_id.to_string();
                    let picker_emoji = emoji.to_string();
                    let full = metrics.text_title();
                    let animate =
                        crate::motion::continuous(crate::motion::level()) && !cx.reduce_motion();
                    let face = div()
                        .id(SharedString::from(format!("quick-react-face-{index}")))
                        .text_size(full)
                        .line_height(gpui::relative(1.0))
                        .child(crate::components::emoji_art::symbol(emoji, full));
                    let face = if animate {
                        face.with_animation(
                            SharedString::from(format!("quick-react-pop-{message_id}-{index}")),
                            Animation::new(crate::motion::duration(
                                POP_STEP * index as u32 + POP_EACH,
                            )),
                            move |el, t| {
                                let local = staggered(t, index);
                                el.relative()
                                    .top(full * (1. - spring(local)) * 0.25)
                                    .opacity(local.min(1.0))
                            },
                        )
                        .into_any_element()
                    } else {
                        face.into_any_element()
                    };
                    // A `Button`, not a styled div: reacting is a command,
                    // and the same rule that made the retry control one
                    // applies here — a pointer-only surface is not a route
                    // keyboard users can take.
                    gpui_component::button::Button::new(SharedString::from(format!(
                        "quick-react-{message_id}-{emoji}"
                    )))
                    .ghost()
                    .rounded_full()
                    .size(cell)
                    .p_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(face)
                    .tooltip(crate::tr!(react_emoji, emoji))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        picker_entity.update(cx, |app, cx| {
                            app.toggle_reaction(&picker_id, &picker_emoji, window, cx)
                        });
                    })
                },
            ));
    crate::motion::rise_in(
        strip,
        SharedString::from(format!("quick-react-strip-{message_id}")),
        metrics.space_md(),
    )
}

/// How long the pointer rests on a chip before it says who reacted.
const HOVER_DELAY: std::time::Duration = std::time::Duration::from_millis(250);

/// How long one emoji takes to pop, and how far behind the previous one it
/// starts: six of them land in about a third of a second.
const POP_EACH: std::time::Duration = std::time::Duration::from_millis(220);
const POP_STEP: std::time::Duration = std::time::Duration::from_millis(28);

/// Where emoji `index` is in its own pop, given `t` through an animation
/// that lasts its delay plus its pop. 0 until its turn, then 0→1.
fn staggered(t: f32, index: usize) -> f32 {
    let delay = POP_STEP.as_secs_f32() * index as f32;
    let total = delay + POP_EACH.as_secs_f32();
    ((t * total - delay) / POP_EACH.as_secs_f32()).clamp(0.0, 1.0)
}

/// An ease-out with a little overshoot: past full size, then back to it.
/// The "back" curve, which settles exactly at 1.
fn spring(t: f32) -> f32 {
    const C1: f32 = 1.70158;
    const C3: f32 = C1 + 1.0;
    let u = t - 1.0;
    1.0 + C3 * u * u * u + C1 * u * u
}

/// How tall the floating reaction pill is, borders and padding included, so
/// the menu can be placed a gap below it.
pub fn reaction_pill_height(metrics: Metrics) -> gpui::Pixels {
    reaction_pill_cell(metrics) + (metrics.space_xs() + metrics.hairline()) * 2.0
}

fn reaction_pill_cell(metrics: Metrics) -> gpui::Pixels {
    metrics.touch_target() * 0.75
}

/// The six quick reactions and the "+" as a card of their own, floating above
/// the message menu the way WhatsApp draws them.
///
/// A press reacts on the way down, in the capture phase. The menu below
/// dismisses itself on any press outside its own bounds, so waiting for the
/// release would take this card away before a click could land on it. Each
/// button keeps its click handler, which is how the keyboard reaches the
/// same reaction.
pub fn render_reaction_pill(
    message_id: &str,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let cell = reaction_pill_cell(metrics);
    let accent = cx.theme().primary;
    div()
        .id("message-reaction-pill")
        .w(crate::app::message_menu::action_width(metrics))
        .flex()
        .justify_between()
        .items_center()
        .px(metrics.space_sm())
        .py(metrics.space_xs())
        .rounded_full()
        .bg(cx.theme().popover.alpha(1.0))
        .border_1()
        .border_color(cx.theme().border.opacity(0.65))
        .shadow_md()
        .children(WhatsAppApp::QUICK_REACTIONS.into_iter().map(|emoji| {
            let press_entity = entity.clone();
            let press_id = message_id.to_string();
            let press_emoji = emoji.to_string();
            let click_entity = entity.clone();
            let click_id = message_id.to_string();
            let click_emoji = emoji.to_string();
            div()
                .id(SharedString::from(format!(
                    "pill-press-{message_id}-{emoji}"
                )))
                .capture_any_mouse_down(move |event, window, cx| {
                    if event.button != gpui::MouseButton::Left {
                        return;
                    }
                    cx.stop_propagation();
                    press_entity.update(cx, |app, cx| {
                        app.react_from_message_menu(&press_id, &press_emoji, window, cx)
                    });
                })
                .child(
                    gpui_component::button::Button::new(SharedString::from(format!(
                        "menu-react-{message_id}-{emoji}"
                    )))
                    .ghost()
                    .rounded_full()
                    .tab_stop(true)
                    .size(cell)
                    .p_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_size(metrics.text_title().min(cell * 0.61))
                            .line_height(gpui::relative(1.0))
                            .child(crate::components::emoji_art::symbol(emoji, cell * 0.75)),
                    )
                    .tooltip(crate::tr!(react_emoji, emoji))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        click_entity.update(cx, |app, cx| {
                            app.react_from_message_menu(&click_id, &click_emoji, window, cx)
                        });
                    }),
                )
        }))
        .child({
            let press_entity = entity.clone();
            let press_id = message_id.to_string();
            let click_entity = entity.clone();
            let click_id = message_id.to_string();
            div()
                .id(SharedString::from(format!("pill-more-press-{message_id}")))
                .capture_any_mouse_down(move |event, window, cx| {
                    if event.button != gpui::MouseButton::Left {
                        return;
                    }
                    cx.stop_propagation();
                    press_entity.update(cx, |app, cx| {
                        app.open_reaction_grid_from_menu(&press_id, window, cx)
                    });
                })
                .child(
                    gpui_component::button::Button::new(SharedString::from(format!(
                        "menu-react-more-{message_id}"
                    )))
                    .ghost()
                    .rounded_full()
                    .tab_stop(true)
                    .size(cell)
                    .p_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(accent.opacity(0.11))
                    .child(
                        Icon::new(IconName::Plus)
                            .small()
                            .text_color(cx.theme().popover_foreground),
                    )
                    .tooltip(crate::tr!(More))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        click_entity.update(cx, |app, cx| {
                            app.open_reaction_grid_from_menu(&click_id, window, cx)
                        });
                    }),
                )
        })
}

/// The full emoji grid behind the pill's "+": the bundled Unicode table
/// the composer's picker searches, drawn under the bubble the way the
/// six-emoji strip is. One tap reacts and closes it, like the strip.
pub fn render_full_reaction_picker(
    message_id: &str,
    query: &str,
    search: Option<Entity<gpui_component::input::InputState>>,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let id = message_id.to_owned();
    let close_entity = entity.clone();
    let dismiss = entity.clone();
    div()
        .id("reaction-emoji-picker")
        .flex()
        .flex_col()
        .gap(metrics.space_sm())
        .w(metrics.touch_target() * 9.0)
        .mt(metrics.space_xs())
        .p(metrics.space_md())
        .rounded_lg()
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .shadow_md()
        .map(|el| liquid_glass::glass_panel(el, Surface::Popover, cx))
        // The wheel belongs to the grid inside: without this it travelled on
        // to the timeline's virtual list, which scrolled the chat out from
        // under the card while the card itself stayed put.
        .on_scroll(|_, _, cx| cx.stop_propagation())
        // A press anywhere else puts the card away, the same way the menu it
        // was opened from goes. The press itself is not consumed, so the
        // message or control under it still answers.
        .on_mouse_down_out(move |_, window, cx| {
            close_entity.update(cx, |app, cx| {
                app.close_reaction_picker(window, cx);
            });
        })
        .children(search.map(|search| {
            div().flex().flex_col().gap(metrics.space_xs()).child(
                crate::components::emoji_grid::grid(
                    "reaction-grid",
                    query,
                    search,
                    metrics,
                    cx,
                    move |emoji, window, cx| {
                        entity.update(cx, |app, cx| app.toggle_reaction(&id, emoji, window, cx));
                    },
                    move |window, cx| {
                        dismiss.update(cx, |app, cx| app.close_reaction_picker(window, cx));
                    },
                ),
            )
        }))
}

/// React, reply and copy, revealed on hover.
///
/// Hover-only is acceptable here because none of the three is the only route
/// to its command: each is also on the message's context menu, which is what
/// keyboard and assistive-technology users reach. What this replaces is a
/// clipboard button welded into every bubble's timestamp line.
pub fn render_hover_actions(
    ids: &BubbleIds,
    message_id: String,
    can_copy: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let reply_id = message_id.clone();
    let reply_entity = entity.clone();
    let copy_id = message_id.clone();
    let copy_entity = entity.clone();
    let picker_id = message_id;
    let picker_entity = entity;

    let action = |id: SharedString, icon: Icon, tip: &'static str| {
        parts::icon_button(id, icon, tip, metrics.scaled(40.)).xsmall()
    };

    div()
        .flex()
        .gap(metrics.space_xxs())
        .items_center()
        .when(
            crate::theme::liquid_glass::clear(cx)
                || crate::theme::ActiveProductTheme::product(cx)
                    .wallpaper
                    .image()
                    .is_some(),
            |el| {
                let strip = el.rounded_full().bg(cx.theme().popover);
                if liquid_glass::clear(cx) {
                    // Redistribute the gaps to pad the end icons without
                    // widening the action gutter on narrow conversations.
                    let pad = metrics.space_xxs() * if can_copy { 1. } else { 0.5 };
                    liquid_glass::glass_panel(
                        strip.gap(gpui::Pixels::default()).px(pad),
                        Surface::Bubble,
                        cx,
                    )
                } else {
                    strip
                }
            },
        )
        .child(
            // Opens the quick-react strip under this bubble, drawn inline
            // rather than as a popup the virtual list cannot anchor. The
            // same emojis are on the message's context menu, which is the
            // route keyboard users take.
            action(
                ids.react.clone(),
                ProductIcon::Smile.into(),
                crate::tr!(React),
            )
            .on_click(move |_, _window, cx| {
                cx.stop_propagation();
                picker_entity.update(cx, |app, cx| app.toggle_reaction_picker(&picker_id, cx));
            }),
        )
        .child(
            action(
                ids.reply.clone(),
                ProductIcon::Reply.into(),
                crate::tr!(Reply),
            )
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                reply_entity.update(cx, |app, cx| app.begin_reply(&reply_id, window, cx));
            }),
        )
        .when(can_copy, |el| {
            el.child(
                action(
                    ids.copy.clone(),
                    Icon::new(IconName::Copy),
                    crate::tr!(Copy),
                )
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    copy_entity.update(cx, |app, cx| app.copy_current_message(&copy_id, cx));
                }),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_emoji_waits_its_turn_then_settles_at_full_size() {
        assert_eq!(staggered(0.0, 3), 0.0, "nothing before its turn");
        assert_eq!(staggered(1.0, 0), 1.0);
        assert_eq!(
            staggered(1.0, 5),
            1.0,
            "the last one finishes with the animation"
        );
        assert!(staggered(0.3, 0) > staggered(0.3, 4), "earlier ones lead");
        assert!(
            (spring(1.0) - 1.0).abs() < 1e-6,
            "settles exactly at full size"
        );
        assert_eq!(spring(0.0), 0.0);
        let peak = (0..=100)
            .map(|i| spring(i as f32 / 100.0))
            .fold(0.0, f32::max);
        assert!(
            peak > 1.05 && peak < 1.15,
            "a small overshoot, not a bounce: {peak}"
        );
    }
}
