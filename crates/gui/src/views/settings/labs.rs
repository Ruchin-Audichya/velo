//! Settings → Velo Labs: experimental features, each with its own switch,
//! all off until the master switch and their own are both on.

use gpui::{prelude::*, *};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _};

use super::panes::{group, label, setting_card, setting_row};
use crate::app::WhatsAppApp;
use crate::components::ProductIcon;
use crate::labs::Labs;
use crate::theme::Metrics;

fn hour_label(hour: u8) -> String {
    match hour % 24 {
        0 => "12 AM".into(),
        12 => "12 PM".into(),
        h if h < 12 => format!("{h} AM"),
        h => format!("{} PM", h - 12),
    }
}

/// One switch bound to one field of [`Labs`].
fn toggle(
    id: &'static str,
    on: bool,
    enabled: bool,
    entity: Entity<WhatsAppApp>,
    set: fn(&mut Labs, bool),
) -> impl IntoElement + 'static {
    Switch::new(id)
        .checked(on)
        .disabled(!enabled)
        .when(enabled, |switch| switch.cursor_pointer())
        .on_click(move |checked, _, cx| {
            let checked = *checked;
            entity.update(cx, |app, cx| {
                app.change_labs(move |labs| set(labs, checked), cx)
            });
        })
}

/// The flask: still while Labs is off; bubbling, with a soft glow, while it
/// is on.
fn flask(on: bool, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    let accent = cx.theme().primary;
    let size = metrics.scaled(44.);
    let bubble = |index: usize| {
        let delay = index as f32 * 0.33;
        div()
            .absolute()
            .left(size * (0.38 + 0.12 * index as f32))
            .bottom(size * 0.3)
            .size(metrics.scaled(4. + index as f32))
            .rounded_full()
            .bg(accent)
            .with_animation(
                SharedString::from(format!("labs-bubble-{index}")),
                Animation::new(crate::motion::duration(std::time::Duration::from_millis(
                    1600,
                )))
                .repeat(),
                move |el, t| {
                    let t = (t + delay).fract();
                    el.bottom(size * (0.3 + 0.55 * t)).opacity((1.0 - t) * 0.9)
                },
            )
    };
    div()
        .relative()
        .size(size)
        .flex_shrink_0()
        .rounded(metrics.radius_xl())
        .flex()
        .items_center()
        .justify_center()
        .bg(if on {
            accent.opacity(0.16)
        } else {
            cx.theme().secondary
        })
        .when(on, |el| el.border_1().border_color(accent.opacity(0.45)))
        .child(
            Icon::new(ProductIcon::Flask)
                .size(size * 0.6)
                .text_color(if on {
                    accent
                } else {
                    cx.theme().muted_foreground
                }),
        )
        .when(
            on && crate::motion::duration(std::time::Duration::from_millis(100)).as_millis() > 1,
            |el| el.children((0..3).map(bubble)),
        )
}

pub fn render(
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let labs = crate::labs::current();
    let on = labs.enabled;
    let muted = cx.theme().muted_foreground;

    let master = {
        let entity = entity.clone();
        div()
            .flex()
            .items_center()
            .gap(metrics.space_xl())
            .p(metrics.space_xl())
            .rounded(metrics.radius_xl())
            .bg(cx.theme().secondary)
            .child(flask(on, metrics, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(metrics.space_xxs())
                    .child(
                        div()
                            .text_size(metrics.text_title())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Velo Labs"),
                    )
                    .child(div().text_size(metrics.text_small()).text_color(muted).child(
                        "Your WhatsApp experience, reimagined. Unlock experimental features, \
                         advanced customisation and more control over your desktop messaging.",
                    )),
            )
            .child(
                Switch::new("labs-master")
                    .checked(on)
                    .cursor_pointer()
                    .on_click(move |checked, _, cx| {
                        let checked = *checked;
                        entity.update(cx, |app, cx| {
                            app.change_labs(move |labs| labs.enabled = checked, cx)
                        });
                    }),
            )
    };

    let ghost = group(
        label("Ghost mode", metrics, cx),
        setting_card(
            vec![
                setting_row(
                    "Hide read receipts",
                    Some(
                        "Read chats in Velo without blue ticks. Your unread count still clears on all your devices. Reading on your phone still sends them.",
                    ),
                    toggle(
                        "labs-receipts",
                        labs.hide_read_receipts,
                        on,
                        entity.clone(),
                        |l, v| l.hide_read_receipts = v,
                    ),
                    metrics,
                    cx,
                ),
                setting_row(
                    "Hide typing",
                    Some(
                        "Others won't see \u{201c}typing\u{2026}\u{201d} while you write in Velo.",
                    ),
                    toggle(
                        "labs-typing",
                        labs.hide_typing,
                        on,
                        entity.clone(),
                        |l, v| l.hide_typing = v,
                    ),
                    metrics,
                    cx,
                ),
            ],
            metrics,
            cx,
        ),
        metrics,
    );

    let quiet_controls = {
        let earlier = entity.clone();
        let later = entity.clone();
        let earlier_end = entity.clone();
        let later_end = entity.clone();
        let step = |id: &'static str,
                    text: &'static str,
                    entity: Entity<WhatsAppApp>,
                    change: fn(&mut Labs)| {
            Button::new(id)
                .label(text)
                .ghost()
                .xsmall()
                .disabled(!on || !labs.quiet_hours)
                .on_click(move |_, _, cx| {
                    entity.update(cx, |app, cx| app.change_labs(change, cx));
                })
        };
        div()
            .flex()
            .items_center()
            .gap(metrics.space_sm())
            .child(step("quiet-start-down", "−", earlier, |l| {
                l.quiet_start = (l.quiet_start + 23) % 24
            }))
            .child(
                div()
                    .text_size(metrics.text_small())
                    .child(hour_label(labs.quiet_start)),
            )
            .child(step("quiet-start-up", "+", later, |l| {
                l.quiet_start = (l.quiet_start + 1) % 24
            }))
            .child(
                div()
                    .text_size(metrics.text_small())
                    .text_color(muted)
                    .child("to"),
            )
            .child(step("quiet-end-down", "−", earlier_end, |l| {
                l.quiet_end = (l.quiet_end + 23) % 24
            }))
            .child(
                div()
                    .text_size(metrics.text_small())
                    .child(hour_label(labs.quiet_end)),
            )
            .child(step("quiet-end-up", "+", later_end, |l| {
                l.quiet_end = (l.quiet_end + 1) % 24
            }))
    };
    let focus = group(
        label("Focus", metrics, cx),
        setting_card(
            vec![
                setting_row(
                    "Focus mode",
                    Some(
                        "No sounds or pop-ups until you switch it off. Messages still arrive and badges still count.",
                    ),
                    toggle("labs-focus", labs.focus, on, entity.clone(), |l, v| {
                        l.focus = v
                    }),
                    metrics,
                    cx,
                ),
                setting_row(
                    "Quiet hours",
                    Some("No sounds or pop-ups every day between these times."),
                    toggle(
                        "labs-quiet",
                        labs.quiet_hours,
                        on,
                        entity.clone(),
                        |l, v| l.quiet_hours = v,
                    ),
                    metrics,
                    cx,
                ),
                div()
                    .px(metrics.space_xl())
                    .py(metrics.space_md())
                    .child(quiet_controls)
                    .into_any_element(),
            ],
            metrics,
            cx,
        ),
        metrics,
    );

    let hidden_rows: Vec<AnyElement> = labs
        .hidden_chats
        .iter()
        .map(|jid| {
            let name = app
                .find_chat(jid)
                .map(|chat| chat.name.clone())
                .unwrap_or_else(|| jid.split('@').next().unwrap_or_default().to_string());
            let show = entity.clone();
            let jid = jid.clone();
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(metrics.space_xl())
                .py(metrics.space_md())
                .child(div().text_size(metrics.text_body()).child(name))
                .child(
                    Button::new(SharedString::from(format!("unhide-{jid}")))
                        .label("Show")
                        .ghost()
                        .small()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let jid = jid.clone();
                            show.update(cx, |app, cx| {
                                app.change_labs(move |l| l.hidden_chats.retain(|h| *h != jid), cx)
                            });
                        }),
                )
                .into_any_element()
        })
        .collect();
    let unpin = entity.clone();
    let mut organise_rows = vec![setting_row(
        "Pinned in Velo",
        Some(
            "Pin as many chats as you like, beyond WhatsApp's three, from a chat's right-click menu. Only this computer sees them.",
        ),
        Button::new("labs-unpin-all")
            .label(format!("{} pinned · Unpin all", labs.local_pins.len()))
            .ghost()
            .small()
            .disabled(labs.local_pins.is_empty())
            .on_click(move |_, _, cx| {
                unpin.update(cx, |app, cx| app.change_labs(|l| l.local_pins.clear(), cx));
            }),
        metrics,
        cx,
    )];
    organise_rows.push(setting_row(
        "Hidden chats",
        Some("Choose Hide chat from a chat's right-click menu to keep it out of your list. Show it again here."),
        div().text_size(metrics.text_small()).text_color(muted).child(format!(
            "{} hidden",
            labs.hidden_chats.len()
        )),
        metrics,
        cx,
    ));
    organise_rows.extend(hidden_rows);
    let organise = group(
        label("Organise", metrics, cx),
        setting_card(organise_rows, metrics, cx),
        metrics,
    );

    let plugins_entity = entity.clone();
    let reset = entity.clone();
    let more = group(
        label("More", metrics, cx),
        setting_card(
            vec![
                setting_row(
                    "Scheduled messages",
                    Some(
                        "Click the calendar beside Send while writing. Velo sends them on time, even with the window closed.",
                    ),
                    div()
                        .text_size(metrics.text_small())
                        .text_color(muted)
                        .child(format!("{} waiting", app.scheduled_count())),
                    metrics,
                    cx,
                ),
                setting_row(
                    "Plugins",
                    Some("Add-ons you install yourself, each asking only for what it needs."),
                    Button::new("labs-plugins")
                        .label("Open")
                        .ghost()
                        .small()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            plugins_entity.update(cx, |app, cx| {
                                app.set_settings_section(crate::app::SettingsSection::Plugins, cx)
                            });
                        }),
                    metrics,
                    cx,
                ),
                setting_row(
                    "Reset Velo Labs",
                    Some("Turns every experiment off and forgets local pins and hidden chats."),
                    Button::new("labs-reset")
                        .label("Reset")
                        .ghost()
                        .small()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            reset.update(cx, |app, cx| {
                                app.change_labs(
                                    |l| {
                                        *l = Labs {
                                            quiet_start: 22,
                                            quiet_end: 7,
                                            ..Labs::default()
                                        }
                                    },
                                    cx,
                                )
                            });
                        }),
                    metrics,
                    cx,
                ),
            ],
            metrics,
            cx,
        ),
        metrics,
    );

    div()
        .flex()
        .flex_col()
        .gap(metrics.space_xxl())
        .child(crate::motion::rise_in(
            master,
            "labs-master-in",
            metrics.space_md(),
        ))
        .child(
            div()
                .opacity(if on { 1.0 } else { 0.55 })
                .flex()
                .flex_col()
                .gap(metrics.space_xxl())
                .child(ghost)
                .child(ghost_timer(&labs, entity.clone(), metrics, cx))
                .child(focus)
                .child(organise),
        )
        .child(messaging(app, &labs, entity.clone(), metrics, cx))
        .child(automation(app, entity.clone(), metrics, cx))
        .child(more)
        .into_any_element()
}

/// Ghost mode for a while, then back to how it was.
fn ghost_timer(labs: &Labs, entity: Entity<WhatsAppApp>, metrics: Metrics, cx: &App) -> AnyElement {
    let enabled = labs.enabled;
    let running = labs.ghost_for_now();
    let muted = cx.theme().muted_foreground;
    let start =
        |id: &'static str, label: &'static str, minutes: i64, entity: Entity<WhatsAppApp>| {
            Button::new(id)
                .label(label)
                .outline()
                .small()
                .disabled(!enabled)
                .when(enabled, |b| b.cursor_pointer())
                .on_click(move |_, _, cx| {
                    entity.update(cx, |app, cx| {
                        app.change_labs(
                            move |l| {
                                l.ghost_until_ms =
                                    Some(wacore::time::now_millis() + minutes * 60_000)
                            },
                            cx,
                        )
                    });
                })
        };
    let stop = entity.clone();
    let status = if running {
        format!(
            "Ghost mode is on until {}.",
            labs.ghost_until_ms
                .map(crate::app::scheduling::when_label)
                .unwrap_or_default()
        )
    } else {
        "Turn both Ghost switches on for a while; they switch back by themselves.".into()
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(metrics.space_md())
        .px(metrics.space_xl())
        .child(
            div()
                .text_size(metrics.text_small())
                .text_color(muted)
                .child(status),
        )
        .child(start("ghost-30", "For 30 minutes", 30, entity.clone()))
        .child(start("ghost-60", "For 1 hour", 60, entity.clone()))
        .child(start("ghost-480", "For 8 hours", 480, entity))
        .when(running, |row| {
            row.child(
                Button::new("ghost-stop")
                    .label("Stop")
                    .ghost()
                    .small()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        stop.update(cx, |app, cx| {
                            app.change_labs(|l| l.ghost_until_ms = None, cx)
                        });
                    }),
            )
        })
        .into_any_element()
}

/// Messaging+: quick replies and reminders. Available whether or not Labs
/// is on, because neither changes what anyone else sees.
fn messaging(
    app: &WhatsAppApp,
    labs: &Labs,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let mut rows: Vec<AnyElement> = Vec::new();
    rows.push(setting_row(
        "Quick replies",
        Some("Type a shortcut like /busy and a space, or pick it from the list above the message box."),
        div(),
        metrics,
        cx,
    ));
    for (name, text) in &labs.quick_replies {
        let remove = entity.clone();
        let key = name.clone();
        rows.push(
            div()
                .flex()
                .items_center()
                .gap(metrics.space_lg())
                .px(metrics.space_xl())
                .py(metrics.space_sm())
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(cx.theme().primary)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("/{}", name.trim_start_matches('/'))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(muted)
                        .child(text.clone()),
                )
                .child(
                    Button::new(SharedString::from(format!("qr-remove-{name}")))
                        .label("Remove")
                        .ghost()
                        .small()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let key = key.clone();
                            remove.update(cx, |app, cx| {
                                app.change_labs(
                                    move |l| l.quick_replies.retain(|(n, _)| *n != key),
                                    cx,
                                )
                            });
                        }),
                )
                .into_any_element(),
        );
    }
    if let Some((shortcut, text)) = app.quick_reply_form.clone() {
        let add = entity.clone();
        rows.push(
            div()
                .flex()
                .items_center()
                .gap(metrics.space_md())
                .px(metrics.space_xl())
                .py(metrics.space_md())
                .child(
                    div()
                        .w(metrics.scaled(120.))
                        .child(gpui_component::input::Input::new(&shortcut)),
                )
                .child(
                    div()
                        .flex_1()
                        .child(gpui_component::input::Input::new(&text)),
                )
                .child(
                    Button::new("qr-add")
                        .label("Add")
                        .primary()
                        .small()
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            add.update(cx, |app, cx| app.add_quick_reply(window, cx));
                        }),
                )
                .into_any_element(),
        );
    }
    rows.push(setting_row(
        "Reminders",
        Some("Right-click a message → Remind me. A notification comes at the time you chose."),
        div()
            .text_size(metrics.text_small())
            .text_color(muted)
            .child(format!("{} set", labs.reminders.len())),
        metrics,
        cx,
    ));
    for reminder in &labs.reminders {
        let open = entity.clone();
        let dismiss = entity.clone();
        let opened = reminder.clone();
        let id = reminder.message_id.clone();
        rows.push(
            div()
                .flex()
                .items_center()
                .gap(metrics.space_lg())
                .px(metrics.space_xl())
                .py(metrics.space_sm())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(metrics.text_small())
                                .text_color(if reminder.fired {
                                    muted
                                } else {
                                    cx.theme().primary
                                })
                                .child(format!(
                                    "{} · {}",
                                    crate::app::scheduling::when_label(reminder.at_ms),
                                    reminder.chat_name
                                )),
                        )
                        .child(div().truncate().child(reminder.preview.clone())),
                )
                .child(
                    Button::new(SharedString::from(format!("rem-open-{id}")))
                        .label("Open")
                        .ghost()
                        .small()
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            let opened = opened.clone();
                            open.update(cx, |app, cx| app.open_reminder(&opened, window, cx));
                        }),
                )
                .child(
                    Button::new(SharedString::from(format!("rem-dismiss-{id}")))
                        .label("Dismiss")
                        .ghost()
                        .small()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let id = id.clone();
                            dismiss.update(cx, |app, cx| app.dismiss_reminder(&id, cx));
                        }),
                )
                .into_any_element(),
        );
    }
    group(
        label("Messaging+", metrics, cx),
        setting_card(rows, metrics, cx),
        metrics,
    )
    .into_any_element()
}

/// Automation: every scheduled message, in every chat.
fn automation(
    app: &WhatsAppApp,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let scheduled = app.all_scheduled();
    let mut rows: Vec<AnyElement> = vec![setting_row(
        "Scheduled messages",
        Some(
            "Sent by Velo's background service on time, even with the window closed, as long as this computer is awake and online. One missed while it was off goes out when it's back.",
        ),
        div()
            .text_size(metrics.text_small())
            .text_color(muted)
            .child(format!("{} waiting", scheduled.len())),
        metrics,
        cx,
    )];
    for item in scheduled {
        let cancel = entity.clone();
        let id = item.id.clone();
        let chat = app
            .find_chat(&item.jid)
            .map(|chat| chat.name.clone())
            .unwrap_or_else(|| item.jid.split('@').next().unwrap_or_default().to_string());
        rows.push(
            div()
                .flex()
                .items_center()
                .gap(metrics.space_lg())
                .px(metrics.space_xl())
                .py(metrics.space_sm())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(metrics.text_small())
                                .text_color(cx.theme().primary)
                                .child(format!(
                                    "{} · {chat}",
                                    crate::app::scheduling::when_label(item.at_ms)
                                )),
                        )
                        .child(div().truncate().child(item.text.clone())),
                )
                .child(
                    Button::new(SharedString::from(format!("sched-cancel-{id}")))
                        .label("Cancel")
                        .ghost()
                        .small()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let id = id.clone();
                            cancel.update(cx, |app, cx| app.cancel_scheduled(id, cx));
                        }),
                )
                .into_any_element(),
        );
    }
    group(
        label("Automation", metrics, cx),
        setting_card(rows, metrics, cx),
        metrics,
    )
    .into_any_element()
}
