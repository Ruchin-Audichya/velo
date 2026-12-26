//! Settings → Velo Labs: experimental features, each with its own switch,
//! all off until the master switch and their own are both on.

use crate::theme::liquid_glass::LiquidSurface as _;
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
                .repeat_synced()
                .with_max_fps(30.),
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
            on && crate::motion::continuous(crate::motion::level()) && !cx.reduce_motion(),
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
                            .child(crate::tr!(labs_active, active)),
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
            .glass_card(cx.theme().secondary, cx)
            .when(on, |el| {
                el.border_1().border_color(cx.theme().primary.opacity(0.4))
            })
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
                    .child(
                        div()
                            .text_size(metrics.text_small())
                            .text_color(muted)
                            .child(if on {
                                crate::tr!(LabsEnabled)
                            } else {
                                crate::tr!(LabsDisabled)
                            }),
                    ),
            )
            .child(
                Switch::new("labs-master")
                    .accessibility_label("Velo Labs")
                    .large()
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

    if shows("ghost mode read receipts blue ticks typing reply privacy")
        || [
            crate::tr!(LabsGhost),
            crate::tr!(LabsRead),
            crate::tr!(LabsReply),
            crate::tr!(LabsOnline),
            crate::tr!(LabsLast),
            crate::tr!(LabsTyping),
        ]
        .into_iter()
        .any(shows)
    {
        let body = setting_card(
            vec![
                setting_row(
                    crate::tr!(LabsRead),
                    Some(crate::tr!(LabsReceiptsHint)),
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
                    crate::tr!(LabsReply),
                    Some(crate::tr!(LabsReplyHint)),
                    toggle(
                        "labs-reply-ticks",
                        labs.receipts_on_reply,
                        on,
                        entity.clone(),
                        |l, v| l.receipts_on_reply = v,
                    ),
                    metrics,
                    cx,
                ),
                setting_row(
                    crate::tr!(LabsOnline),
                    Some(crate::tr!(LabsOnlineHint)),
                    toggle(
                        "labs-online",
                        labs.hide_online,
                        on,
                        entity.clone(),
                        |l, v| l.hide_online = v,
                    ),
                    metrics,
                    cx,
                ),
                setting_row(
                    crate::tr!(LabsLast),
                    Some(crate::tr!(LabsSeenHint)),
                    toggle(
                        "labs-last-seen",
                        labs.freeze_last_seen,
                        on,
                        entity.clone(),
                        |l, v| l.freeze_last_seen = v,
                    ),
                    metrics,
                    cx,
                ),
                setting_row(
                    crate::tr!(LabsTyping),
                    Some(crate::tr!(LabsTypingHint)),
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
            crate::tr!(LabsGhost),
            crate::tr!(LabsGhostHint),
            count(&[
                labs.hide_read_receipts,
                labs.hide_typing,
                labs.receipts_on_reply,
                labs.hide_online,
                labs.freeze_last_seen,
                labs.ghost_for_now(),
            ]),
            body,
            metrics,
            cx,
        ));
    }

    if shows("deleted messages statuses anti delete revoke view")
        || [crate::tr!(LabsDeleted), crate::tr!(LabsView)]
            .into_iter()
            .any(shows)
    {
        let body = setting_card(
            vec![setting_row(
                crate::tr!(LabsView),
                Some(crate::tr!(LabsKeepHint)),
                toggle(
                    "labs-deleted",
                    labs.show_deleted,
                    on,
                    entity.clone(),
                    |l, v| l.show_deleted = v,
                ),
                metrics,
                cx,
            )],
            metrics,
            cx,
        )
        .into_any_element();
        modules.push(module(
            Icon::new(IconName::Eye),
            crate::tr!(LabsDeleted),
            crate::tr!(LabsDeletedHint),
            count(&[labs.show_deleted]),
            body,
            metrics,
            cx,
        ));
    }

    if shows("focus quiet hours notifications sounds exceptions do not disturb")
        || [
            crate::tr!(LabsFocus),
            crate::tr!(LabsQuiet),
            crate::tr!(LabsAllowed),
        ]
        .into_iter()
        .any(shows)
    {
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
                    .child(crate::tr!(LabsFrom)),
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
                    .child(crate::tr!(LabsTo)),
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
                crate::tr!(LabsFocus),
                Some(crate::tr!(LabsFocusHint)),
                toggle("labs-focus", labs.focus, on, entity.clone(), |l, v| {
                    l.focus = v
                }),
                metrics,
                cx,
            ),
            setting_row(
                crate::tr!(LabsQuiet),
                Some(crate::tr!(LabsHoursHint)),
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
                crate::tr!(LabsAllowed),
                Some(crate::tr!(LabsAllowHint)),
                div()
                    .text_size(metrics.text_small())
                    .text_color(muted)
                    .child(crate::tr!(labs_chats, labs.focus_exceptions.len())),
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
                        .label(crate::tr!(Remove))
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
            crate::tr!(LabsFocusTitle),
            crate::tr!(LabsQuietHint),
            count(&[labs.focus, labs.quiet_hours]),
            setting_card(rows, metrics, cx).into_any_element(),
            metrics,
            cx,
        ));
    }

    if shows("organise pins pinned unlimited")
        || [crate::tr!(LabsOrganise), crate::tr!(LabsPinned)]
            .into_iter()
            .any(shows)
    {
        let unpin = entity.clone();
        let body = setting_card(
            vec![setting_row(
                crate::tr!(LabsPinned),
                Some(crate::tr!(LabsPinsHint)),
                Button::new("labs-unpin-all")
                    .label(crate::tr!(labs_pins, labs.local_pins.len()))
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
            crate::tr!(LabsOrganise),
            crate::tr!(LabsOrderHint),
            count(&[!labs.local_pins.is_empty()]),
            body,
            metrics,
            cx,
        ));
    }

    if shows("privacy hidden chats hide pin lock vault")
        || [crate::tr!(LabsVault), crate::tr!(LabsHidden)]
            .into_iter()
            .any(shows)
    {
        modules.push(module(
            Icon::new(ProductIcon::Lock),
            crate::tr!(LabsVault),
            crate::tr!(LabsHiddenHint),
            count(&[!labs.hidden_chats.is_empty()]),
            privacy(app, &labs, entity.clone(), metrics, cx),
            metrics,
            cx,
        ));
    }

    if shows("messaging quick replies shortcuts templates reminders remind me")
        || [
            crate::tr!(LabsMessaging),
            crate::tr!(LabsQuick),
            crate::tr!(LabsReminders),
        ]
        .into_iter()
        .any(shows)
    {
        modules.push(module(
            Icon::new(ProductIcon::MessageSquare),
            crate::tr!(LabsMessaging),
            crate::tr!(LabsRepliesHint),
            labs.quick_replies.len().min(1) + labs.reminders.len().min(1),
            messaging(app, &labs, entity.clone(), metrics, cx),
            metrics,
            cx,
        ));
    }

    if shows("automation scheduled messages schedule recurring daily weekly monthly")
        || [crate::tr!(LabsAuto)].into_iter().any(shows)
    {
        modules.push(module(
            Icon::new(ProductIcon::CalendarClock),
            crate::tr!(LabsAuto),
            crate::tr!(LabsScheduleHint),
            app.scheduled_count().min(1),
            automation(app, entity.clone(), metrics, cx),
            metrics,
            cx,
        ));
    }

    if shows("sender device sent from android iphone apple computer")
        || [crate::tr!(LabsDevice), crate::tr!(LabsDeviceMark)]
            .into_iter()
            .any(shows)
    {
        let body = setting_card(
            vec![setting_row(
                crate::tr!(LabsDeviceMark),
                Some(crate::tr!(LabsDeviceMarkHint)),
                toggle(
                    "labs-sender-device",
                    labs.show_sender_device,
                    on,
                    entity.clone(),
                    |l, v| l.show_sender_device = v,
                ),
                metrics,
                cx,
            )],
            metrics,
            cx,
        )
        .into_any_element();
        modules.push(module(
            Icon::new(ProductIcon::DeviceComputer),
            crate::tr!(LabsDevice),
            crate::tr!(LabsDeviceHint),
            count(&[labs.show_sender_device]),
            body,
            metrics,
            cx,
        ));
    }

    if shows("calls call buttons header phone video")
        || [crate::tr!(LabsCalls), crate::tr!(LabsHideCalls)]
            .into_iter()
            .any(shows)
    {
        let body = setting_card(
            vec![setting_row(
                crate::tr!(LabsHideCalls),
                Some(crate::tr!(LabsCallsHint)),
                toggle(
                    "labs-hide-calls",
                    labs.hide_call_buttons,
                    on,
                    entity.clone(),
                    |l, v| l.hide_call_buttons = v,
                ),
                metrics,
                cx,
            )],
            metrics,
            cx,
        )
        .into_any_element();
        modules.push(module(
            Icon::new(ProductIcon::Phone),
            crate::tr!(LabsCalls),
            crate::tr!(LabsHeaderHint),
            count(&[labs.hide_call_buttons]),
            body,
            metrics,
            cx,
        ));
    }

    if shows("plugins add-ons reset")
        || [crate::tr!(LabsPlugins), crate::tr!(LabsReset)]
            .into_iter()
            .any(shows)
    {
        let plugins_entity = entity.clone();
        let reset = entity.clone();
        let body = setting_card(
            vec![
                setting_row(
                    crate::tr!(LabsPlugins),
                    Some(crate::tr!(LabsPluginsHint)),
                    Button::new("labs-plugins")
                        .label(crate::tr!(Open))
                        .outline()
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
                    crate::tr!(LabsReset),
                    Some(crate::tr!(LabsResetHint)),
                    Button::new("labs-reset")
                        .label(crate::tr!(LabsResetButton))
                        .outline()
                        .small()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            reset.update(cx, |app, cx| {
                                app.change_labs(
                                    |l| {
                                        *l = Labs {
                                            quiet_start: 22,
                                            quiet_end: 7,
                                            quick_replies: std::mem::take(&mut l.quick_replies),
                                            reminders: std::mem::take(&mut l.reminders),
                                            voice_speed: l.voice_speed,
                                            auto_download: l.auto_download,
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
            crate::tr!(LabsPluginGroup),
            crate::tr!(LabsMoreHint),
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
                .map(gpui_component::input::Input::new),
        )
        .when(empty, |el| {
            el.child(div().text_color(muted).child(crate::tr!(LabsEmpty)))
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
                        .child(crate::tr!(LabsExperimental)),
                )
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().foreground)
                        .child(crate::tr!(LabsWarningHint)),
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
        crate::tr!(LabsHidden),
        Some(crate::tr!(LabsHideHint)),
        div()
            .text_size(metrics.text_small())
            .text_color(muted)
            .child(crate::tr!(labs_hidden, labs.hidden_chats.len())),
        metrics,
        cx,
    )];
    if let Some(pin) = app.pin_input.clone() {
        let act = entity.clone();
        let label = if labs.hidden_pin.is_none() {
            crate::tr!(LabsSetPin)
        } else if locked {
            crate::tr!(LabsUnlock)
        } else {
            crate::tr!(LabsChangePin)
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
                            .label(crate::tr!(LabsLock))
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
                .child(crate::tr!(LabsPinHelp))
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
                        .label(crate::tr!(LabsShow))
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
        crate::tr!(
            labs_until,
            labs.ghost_until_ms
                .map(crate::app::scheduling::when_label)
                .unwrap_or_default()
        )
    } else {
        crate::tr!(LabsTimerHint).into()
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
        .child(start("ghost-30", crate::tr!(LabsHalf), 30, entity.clone()))
        .child(start("ghost-60", crate::tr!(LabsHour), 60, entity.clone()))
        .child(start("ghost-480", crate::tr!(LabsEight), 480, entity))
        .when(running, |row| {
            row.child(
                Button::new("ghost-stop")
                    .label(crate::tr!(LabsStop))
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
        crate::tr!(LabsQuick),
        Some(crate::tr!(LabsShortcutHint)),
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
                        .label(crate::tr!(Remove))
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
                        .label(crate::tr!(LabsAdd))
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
        crate::tr!(LabsReminders),
        Some(crate::tr!(LabsReminderHint)),
        div()
            .text_size(metrics.text_small())
            .text_color(muted)
            .child(crate::tr!(labs_reminders, labs.reminders.len())),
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
                        .label(crate::tr!(Open))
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
                        .label(crate::tr!(LabsDismiss))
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
        label(crate::tr!(LabsMessaging), metrics, cx),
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
        crate::tr!(LabsScheduled),
        Some(crate::tr!(LabsServiceHint)),
        div()
            .text_size(metrics.text_small())
            .text_color(muted)
            .child(crate::tr!(labs_waiting, scheduled.len())),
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
                        .label(crate::tr!(Cancel))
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
        label(crate::tr!(LabsAuto), metrics, cx),
        setting_card(rows, metrics, cx),
        metrics,
    )
    .into_any_element()
}
