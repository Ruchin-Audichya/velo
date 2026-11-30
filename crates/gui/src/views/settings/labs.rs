//! Settings → Velo Labs: experimental features, each with its own switch,
//! all off until the master switch and their own are both on.

use gpui::{prelude::*, *};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::{ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _};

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

/// One module of Labs: an icon, a name, what it is for, how many of its
/// switches are on, and its settings beneath.
fn module(
    icon: Icon,
    title: &'static str,
    description: &'static str,
    active: usize,
    body: AnyElement,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let primary = cx.theme().primary;
    div()
        .flex()
        .flex_col()
        .gap(metrics.space_md())
        .child(
            div()
                .flex()
                .items_center()
                .gap(metrics.space_md())
                .child(
                    div()
                        .size(metrics.scaled(32.))
                        .flex_shrink_0()
                        .rounded(metrics.radius_lg())
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(primary.opacity(0.14))
                        .child(icon.size(metrics.icon_small()).text_color(primary)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(metrics.text_body())
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(metrics.text_small())
                                .text_color(cx.theme().muted_foreground)
                                .child(description),
                        ),
                )
                .when(active > 0, |row| {
                    row.child(
                        div()
                            .flex_shrink_0()
                            .px(metrics.space_md())
                            .py(metrics.space_xxs())
                            .rounded_full()
                            .bg(primary.opacity(0.16))
                            .text_color(primary)
                            .text_size(metrics.text_small())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{active} on")),
                    )
                }),
        )
        .child(body)
        .into_any_element()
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
    let query = app
        .labs_search
        .as_ref()
        .map(|input| input.read(cx).value().to_lowercase())
        .unwrap_or_default();
    let shows =
        |words: &str| query.trim().is_empty() || words.to_lowercase().contains(query.trim());

    let master = {
        let entity = entity.clone();
        div()
            .flex()
            .items_center()
            .gap(metrics.space_xl())
            .p(metrics.space_xl())
            .rounded(metrics.radius_xl())
            .bg(cx.theme().secondary)
            .when(on, |el| el.border_1().border_color(cx.theme().primary.opacity(0.4)))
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
                        if on {
                            "Experiments are on. Each one below still has its own switch."
                        } else {
                            "Your WhatsApp experience, reimagined. Switch Labs on to use the experiments below; until then none of them does anything."
                        },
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

    let count = |flags: &[bool]| {
        if on {
            flags.iter().filter(|f| **f).count()
        } else {
            0
        }
    };
    let mut modules: Vec<AnyElement> = Vec::new();

    if shows("ghost mode read receipts blue ticks typing reply privacy") {
        let body = setting_card(
            vec![
                setting_row(
                    "Hide read receipts",
                    Some("Read chats in Velo without blue ticks. Your unread count still clears everywhere. Reading on your phone still sends them."),
                    toggle("labs-receipts", labs.hide_read_receipts, on, entity.clone(), |l, v| l.hide_read_receipts = v),
                    metrics,
                    cx,
                ),
                setting_row(
                    "Blue ticks once you reply",
                    Some("While read receipts are hidden, replying in a chat sends its ticks: by then they know you read it."),
                    toggle("labs-reply-ticks", labs.receipts_on_reply, on, entity.clone(), |l, v| l.receipts_on_reply = v),
                    metrics,
                    cx,
                ),
                setting_row(
                    "Hide online status",
                    Some("Velo shows you online while its window is in use. With this on it never does."),
                    toggle("labs-online", labs.hide_online, on, entity.clone(), |l, v| l.hide_online = v),
                    metrics,
                    cx,
                ),
                setting_row(
                    "Freeze last seen",
                    Some("Last seen is taken when you go offline after being online. Velo stays offline throughout, so using Velo never moves it. Implies hiding online."),
                    toggle("labs-last-seen", labs.freeze_last_seen, on, entity.clone(), |l, v| l.freeze_last_seen = v),
                    metrics,
                    cx,
                ),
                setting_row(
                    "Hide typing",
                    Some("Others won't see \u{201c}typing\u{2026}\u{201d} while you write in Velo."),
                    toggle("labs-typing", labs.hide_typing, on, entity.clone(), |l, v| l.hide_typing = v),
                    metrics,
                    cx,
                ),
                div()
                    .px(metrics.space_xl())
                    .py(metrics.space_md())
                    .child(ghost_timer(&labs, entity.clone(), metrics, cx))
                    .into_any_element(),
            ],
            metrics,
            cx,
        )
        .into_any_element();
        modules.push(module(
            Icon::new(ProductIcon::Shield),
            "Ghost mode",
            "Read and write without being watched. Velo can only speak for itself: your phone still shows you online, sends ticks and updates last seen when you use it.",
            count(&[labs.hide_read_receipts, labs.hide_typing, labs.receipts_on_reply, labs.hide_online, labs.freeze_last_seen, labs.ghost_for_now()]),
            body,
            metrics,
            cx,
        ));
    }

    if shows("deleted messages statuses anti delete revoke view") {
        let body = setting_card(
            vec![setting_row(
                "View deleted content",
                Some("When someone deletes a message or status for everyone, Velo keeps what it already had and shows it, marked ⊘ Deleted. Only deletions that arrive while this is on, for messages Velo received first. Your own deletions still wipe."),
                toggle("labs-deleted", labs.show_deleted, on, entity.clone(), |l, v| l.show_deleted = v),
                metrics,
                cx,
            )],
            metrics,
            cx,
        )
        .into_any_element();
        modules.push(module(
            Icon::new(IconName::Eye),
            "Deleted messages",
            "Read messages and view statuses their senders deleted.",
            count(&[labs.show_deleted]),
            body,
            metrics,
            cx,
        ));
    }

    if shows("focus quiet hours notifications sounds exceptions do not disturb") {
        let stepper = |id: &'static str,
                       text: &'static str,
                       entity: Entity<WhatsAppApp>,
                       change: fn(&mut Labs)| {
            Button::new(id)
                .label(text)
                .outline()
                .small()
                .disabled(!on || !labs.quiet_hours)
                .when(on && labs.quiet_hours, |b| b.cursor_pointer())
                .on_click(move |_, _, cx| {
                    entity.update(cx, |app, cx| app.change_labs(change, cx));
                })
        };
        let hours = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(metrics.space_md())
            .px(metrics.space_xl())
            .py(metrics.space_md())
            .child(
                div()
                    .text_size(metrics.text_small())
                    .text_color(muted)
                    .child("From"),
            )
            .child(stepper("quiet-start-down", "−", entity.clone(), |l| {
                l.quiet_start = (l.quiet_start + 23) % 24
            }))
            .child(
                div()
                    .min_w(metrics.scaled(56.))
                    .text_size(metrics.text_body())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(hour_label(labs.quiet_start)),
            )
            .child(stepper("quiet-start-up", "+", entity.clone(), |l| {
                l.quiet_start = (l.quiet_start + 1) % 24
            }))
            .child(
                div()
                    .text_size(metrics.text_small())
                    .text_color(muted)
                    .child("to"),
            )
            .child(stepper("quiet-end-down", "−", entity.clone(), |l| {
                l.quiet_end = (l.quiet_end + 23) % 24
            }))
            .child(
                div()
                    .min_w(metrics.scaled(56.))
                    .text_size(metrics.text_body())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(hour_label(labs.quiet_end)),
            )
            .child(stepper("quiet-end-up", "+", entity.clone(), |l| {
                l.quiet_end = (l.quiet_end + 1) % 24
            }))
            .into_any_element();
        let mut rows = vec![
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
            hours,
            setting_row(
                "Allowed through",
                Some("Right-click a chat → Allow during Focus to let it notify anyway."),
                div()
                    .text_size(metrics.text_small())
                    .text_color(muted)
                    .child(format!("{} chats", labs.focus_exceptions.len())),
                metrics,
                cx,
            ),
        ];
        rows.extend(labs.focus_exceptions.iter().map(|jid| {
            let name = app
                .find_chat(jid)
                .map(|c| c.name.clone())
                .unwrap_or_else(|| jid.split('@').next().unwrap_or_default().to_string());
            let remove = entity.clone();
            let jid = jid.clone();
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(metrics.space_xl())
                .py(metrics.space_sm())
                .child(div().text_size(metrics.text_body()).child(name))
                .child(
                    Button::new(SharedString::from(format!("focus-allow-{jid}")))
                        .label("Remove")
                        .ghost()
                        .small()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let jid = jid.clone();
                            remove.update(cx, |app, cx| {
                                app.change_labs(
                                    move |l| l.focus_exceptions.retain(|j| *j != jid),
                                    cx,
                                )
                            });
                        }),
                )
                .into_any_element()
        }));
        modules.push(module(
            Icon::new(ProductIcon::BellOff),
            "Focus",
            "Quiet when you need it, with the people who matter still getting through.",
            count(&[labs.focus, labs.quiet_hours]),
            setting_card(rows, metrics, cx).into_any_element(),
            metrics,
            cx,
        ));
    }

    if shows("organise pins pinned unlimited") {
        let unpin = entity.clone();
        let body = setting_card(
            vec![setting_row(
                "Pinned in Velo",
                Some("Pin as many chats as you like, beyond WhatsApp's three, from a chat's right-click menu. Only this computer sees them."),
                Button::new("labs-unpin-all")
                    .label(format!("{} pinned · Unpin all", labs.local_pins.len()))
                    .outline()
                    .small()
                    .disabled(labs.local_pins.is_empty())
                    .on_click(move |_, _, cx| {
                        unpin.update(cx, |app, cx| app.change_labs(|l| l.local_pins.clear(), cx));
                    }),
                metrics,
                cx,
            )],
            metrics,
            cx,
        )
        .into_any_element();
        modules.push(module(
            Icon::new(ProductIcon::Pin),
            "Organise",
            "Your list, your order.",
            count(&[!labs.local_pins.is_empty()]),
            body,
            metrics,
            cx,
        ));
    }

    if shows("privacy hidden chats hide pin lock vault") {
        modules.push(module(
            Icon::new(ProductIcon::Lock),
            "Privacy vault",
            "Hidden chats, behind a PIN if you like. Hidden is not encrypted: the chats stay on this computer as before.",
            count(&[!labs.hidden_chats.is_empty()]),
            privacy(app, &labs, entity.clone(), metrics, cx),
            metrics,
            cx,
        ));
    }

    if shows("messaging quick replies shortcuts templates reminders remind me") {
        modules.push(module(
            Icon::new(ProductIcon::MessageSquare),
            "Messaging+",
            "Quick replies and reminders. These work whether or not Labs is on.",
            labs.quick_replies.len().min(1) + labs.reminders.len().min(1),
            messaging(app, &labs, entity.clone(), metrics, cx),
            metrics,
            cx,
        ));
    }

    if shows("automation scheduled messages schedule recurring daily weekly monthly") {
        modules.push(module(
            Icon::new(ProductIcon::CalendarClock),
            "Automation",
            "Messages that send themselves, once or on repeat.",
            app.scheduled_count().min(1),
            automation(app, entity.clone(), metrics, cx),
            metrics,
            cx,
        ));
    }

    if shows("calls call buttons header phone video") {
        let body = setting_card(
            vec![setting_row(
                "Hide call buttons",
                Some("Keep the voice and video call buttons out of the chat header. Calls can still come in."),
                toggle("labs-hide-calls", labs.hide_call_buttons, on, entity.clone(), |l, v| l.hide_call_buttons = v),
                metrics,
                cx,
            )],
            metrics,
            cx,
        )
        .into_any_element();
        modules.push(module(
            Icon::new(ProductIcon::Phone),
            "Calls",
            "A calmer chat header.",
            count(&[labs.hide_call_buttons]),
            body,
            metrics,
            cx,
        ));
    }

    if shows("plugins add-ons reset") {
        let plugins_entity = entity.clone();
        let reset = entity.clone();
        let body = setting_card(
            vec![
                setting_row(
                    "Plugins",
                    Some("Add-ons you install yourself, each asking only for what it needs."),
                    Button::new("labs-plugins").label("Open").outline().small().cursor_pointer().on_click(move |_, _, cx| {
                        plugins_entity.update(cx, |app, cx| app.set_settings_section(crate::app::SettingsSection::Plugins, cx));
                    }),
                    metrics,
                    cx,
                ),
                setting_row(
                    "Reset Velo Labs",
                    Some("Turns every experiment off and forgets local pins, hidden chats and the PIN. Quick replies and reminders stay."),
                    Button::new("labs-reset").label("Reset").outline().small().cursor_pointer().on_click(move |_, _, cx| {
                        reset.update(cx, |app, cx| {
                            app.change_labs(
                                |l| {
                                    *l = Labs {
                                        quiet_start: 22,
                                        quiet_end: 7,
                                        quick_replies: std::mem::take(&mut l.quick_replies),
                                        reminders: std::mem::take(&mut l.reminders),
                                        voice_speed: l.voice_speed,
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
        )
        .into_any_element();
        modules.push(module(
            Icon::new(IconName::LayoutDashboard),
            "Plugins and reset",
            "Add-ons, and a clean slate.",
            0,
            body,
            metrics,
            cx,
        ));
    }

    let empty = modules.is_empty();
    div()
        .flex()
        .flex_col()
        .gap(metrics.space_xxl())
        .child(crate::motion::rise_in(
            master,
            "labs-master-in",
            metrics.space_md(),
        ))
        .child(experimental_notice(metrics, cx))
        .children(
            app.labs_search
                .as_ref()
                .map(|input| gpui_component::input::Input::new(input)),
        )
        .when(empty, |el| {
            el.child(div().text_color(muted).child("No experiment matches that."))
        })
        .children(modules.into_iter().enumerate().map(|(index, module)| {
            crate::motion::stagger_in(
                div().child(module),
                SharedString::from(format!("labs-module-{index}")),
                index,
                metrics.space_sm(),
            )
        }))
        .into_any_element()
}

/// Said once, above every experiment.
fn experimental_notice(metrics: Metrics, cx: &App) -> AnyElement {
    let warning = cx.theme().warning;
    div()
        .flex()
        .items_start()
        .gap(metrics.space_md())
        .p(metrics.space_lg())
        .rounded(metrics.radius_lg())
        .border_1()
        .border_color(warning.opacity(0.5))
        .bg(warning.opacity(0.12))
        .child(
            Icon::new(IconName::TriangleAlert)
                .size(metrics.icon_small())
                .text_color(warning),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(metrics.space_xxs())
                .child(
                    div()
                        .text_size(metrics.text_body())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Experimental"),
                )
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().foreground)
                        .child("These features change how Velo behaves on WhatsApp's network and may break, or stop working, at any time. They only affect Velo, not your phone. Velo is an unofficial client: using one, with or without Labs, may lead WhatsApp to restrict an account."),
                ),
        )
        .into_any_element()
}

/// Hidden chats, and the PIN that guards their list.
fn privacy(
    app: &WhatsAppApp,
    labs: &Labs,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let locked = labs.hidden_pin.is_some() && !app.hidden_unlocked;
    let mut rows = vec![setting_row(
        "Hidden chats",
        Some(
            "Right-click a chat → Hide chat to keep it out of your list, search and the command palette.",
        ),
        div()
            .text_size(metrics.text_small())
            .text_color(muted)
            .child(format!("{} hidden", labs.hidden_chats.len())),
        metrics,
        cx,
    )];
    if let Some(pin) = app.pin_input.clone() {
        let act = entity.clone();
        let label = if labs.hidden_pin.is_none() {
            "Set PIN"
        } else if locked {
            "Unlock"
        } else {
            "Change PIN"
        };
        let lock = entity.clone();
        rows.push(
            div()
                .flex()
                .items_center()
                .gap(metrics.space_md())
                .px(metrics.space_xl())
                .py(metrics.space_md())
                .child(
                    div()
                        .w(metrics.scaled(160.))
                        .child(gpui_component::input::Input::new(&pin)),
                )
                .child(
                    Button::new("labs-pin")
                        .label(label)
                        .primary()
                        .small()
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            act.update(cx, |app, cx| app.submit_hidden_pin(window, cx));
                        }),
                )
                .when(labs.hidden_pin.is_some() && !locked, |row| {
                    row.child(
                        Button::new("labs-lock")
                            .label("Lock")
                            .outline()
                            .small()
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                lock.update(cx, |app, cx| {
                                    app.hidden_unlocked = false;
                                    cx.notify();
                                });
                            }),
                    )
                })
                .into_any_element(),
        );
    }
    if locked {
        rows.push(
            div()
                .px(metrics.space_xl())
                .py(metrics.space_md())
                .text_size(metrics.text_small())
                .text_color(muted)
                .child("Enter your PIN to see and show hidden chats.")
                .into_any_element(),
        );
    } else {
        rows.extend(labs.hidden_chats.iter().map(|jid| {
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
                .py(metrics.space_sm())
                .child(div().text_size(metrics.text_body()).child(name))
                .child(
                    Button::new(SharedString::from(format!("unhide-{jid}")))
                        .label("Show")
                        .outline()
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
        }));
    }
    setting_card(rows, metrics, cx).into_any_element()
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
