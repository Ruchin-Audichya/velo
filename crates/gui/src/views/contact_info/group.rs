//! The group settings and join-request panels share Back, Close and Escape.
//! A virtual list keeps a long queue of applicants from burying the controls.
use super::*;
use crate::app::group_actions::{GroupPanel, action_label, applicant_label};
use velo_core::{GroupApplication, GroupCommand};

pub(super) fn render(
    panel: &GroupPanel,
    roster: Option<&GroupRoster>,
    busy: bool,
    connected: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let group = roster.filter(|r| r.member_actor() == Some(panel.actor.as_str()));
    let admin = group.filter(|r| r.admin_actor().is_some());
    let rows = admin.and(panel.applications.as_ref());
    let back = entity.clone();
    let close = entity.clone();
    let previous = if rows.is_some() {
        crate::tr!(GroupSettings)
    } else {
        crate::tr!(ChatHeaderGroupInfo)
    };
    let body = if let Some(rows) = rows {
        applications(panel, rows.clone(), busy || !connected, entity, metrics, cx)
            .into_any_element()
    } else {
        settings(panel, group, busy, connected, entity, metrics, cx).into_any_element()
    };
    div()
        .id("group-settings")
        .debug_selector(|| "group-settings".into())
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::material::panel(cx, cx.theme().sidebar))
        .text_color(cx.theme().foreground)
        .border_l_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .px(metrics.space_sm())
                .py(metrics.space_md())
                .child(
                    Button::new("group-settings-back")
                        .ghost()
                        .icon(IconName::ArrowLeft)
                        .label(previous)
                        .accessibility_label(previous)
                        .tab_stop(true)
                        .on_click(move |_, window, cx| {
                            back.update(cx, |app, cx| app.close_group_panel(window, cx))
                        }),
                )
                .child(
                    Button::new("group-settings-close")
                        .ghost()
                        .icon(IconName::Close)
                        .accessibility_label(crate::tr!(Close))
                        .tooltip(crate::tr!(Close))
                        .tab_stop(true)
                        .on_click(move |_, window, cx| {
                            close.update(cx, |app, cx| {
                                app.group_panel = None;
                                app.contact_info_open = false;
                                app.hide_members(window, cx);
                            })
                        }),
                ),
        )
        .child(crate::motion::slide_in_right(
            div().flex().flex_col().flex_1().min_h_0().child(body),
            if rows.is_some() {
                "requests-in"
            } else {
                "group-settings-in"
            },
            metrics.space_md(),
        ))
}

fn command_button(
    id: impl Into<ElementId>,
    panel: &GroupPanel,
    command: GroupCommand,
    disabled: bool,
    entity: &Entity<WhatsAppApp>,
) -> Button {
    let label = action_label(&command);
    let app = entity.clone();
    let jid = panel.jid.clone();
    let actor = panel.actor.clone();
    Button::new(id)
        .outline()
        .label(label)
        .accessibility_label(label)
        .tab_stop(true)
        .disabled(disabled)
        .on_click(move |_, _, cx| {
            app.update(cx, |app, cx| {
                app.begin_group_command(&jid, &actor, command.clone(), cx)
            })
        })
}

fn settings(
    panel: &GroupPanel,
    roster: Option<&GroupRoster>,
    busy: bool,
    connected: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let disabled = busy || !connected;
    let admin = roster
        .filter(|r| r.admin_actor().is_some())
        .and_then(|r| r.details.as_ref());
    let actions =
        |id: &'static str, command| command_button(id, panel, command, disabled, &entity).w_full();
    let section = |title: &'static str| {
        div()
            .pt(metrics.space_md())
            .text_size(metrics.text_small())
            .text_color(cx.theme().muted_foreground)
            .child(title)
    };
    let permission =
        |title: &'static str, id: &'static str, restricted, command: fn(bool) -> GroupCommand| {
            div()
                .flex()
                .flex_col()
                .gap(metrics.space_xs())
                .child(section(title))
                .child(div().flex().flex_wrap().gap(metrics.space_xs()).children(
                    [false, true].map(|admins| {
                        let label = action_label(&command(admins));
                        let key = SharedString::from(format!("{id}-{admins}"));
                        let chosen = admins == restricted;
                        let button = if chosen {
                            Button::new(key)
                                .ghost()
                                .label(label)
                                .toggled(true)
                                .disabled(true)
                                .tab_stop(false)
                                .text_color(cx.theme().foreground)
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .bg(cx.theme().primary.opacity(0.18))
                        } else {
                            command_button(key, panel, command(admins), disabled, &entity)
                                .toggled(false)
                        };
                        button
                            .small()
                            .accessibility_label(format!("{title} · {label}"))
                    }),
                ))
        };
    let reload = entity.clone();
    div()
        .id("group-settings-body")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(metrics.space_lg())
        .pb(metrics.space_lg())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(metrics.space_sm())
                .child(
                    div()
                        .text_size(metrics.text_heading())
                        .child(crate::tr!(GroupSettings)),
                )
                .when(busy, |el| el.child(section(crate::tr!(GroupWorking))))
                .when_some(admin, |el, details| {
                    el.child(permission(
                        crate::tr!(GroupSendMessages),
                        "post",
                        details.announce_only,
                        GroupCommand::SetAnnouncement,
                    ))
                    .child(permission(
                        crate::tr!(GroupEditInfo),
                        "edit",
                        details.locked,
                        GroupCommand::SetLocked,
                    ))
                    .child(section(crate::tr!(GroupInvitations)))
                    .child(actions("copy-group-invite", GroupCommand::CopyInvite))
                    .child(actions("reset-group-invite", GroupCommand::ResetInvite))
                    .child(actions(
                        "show-group-applications",
                        GroupCommand::ListApplications,
                    ))
                })
                .when(admin.is_none() && !busy, |el| {
                    el.child(section(crate::tr!(GroupAdminRequired)))
                })
                .when(roster.is_none() && !busy, |el| {
                    el.child(
                        Button::new("group-settings-reload")
                            .outline()
                            .label(crate::tr!(ReloadMembers))
                            .w_full()
                            .tab_stop(true)
                            .disabled(!connected)
                            .on_click(move |_, _, cx| {
                                reload.update(cx, |app, cx| app.refresh_members(cx))
                            }),
                    )
                })
                .when(roster.is_some(), |el| {
                    el.child(
                        div().pt(metrics.space_lg()).child(
                            actions("leave-group", GroupCommand::Leave)
                                .danger()
                                .outline(),
                        ),
                    )
                }),
        )
}

fn applications(
    panel: &GroupPanel,
    requests: Arc<Vec<GroupApplication>>,
    disabled: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let count = requests.len();
    let refresh = command_button(
        "refresh-applications",
        panel,
        GroupCommand::ListApplications,
        disabled,
        &entity,
    )
    .label(crate::tr!(GroupRefresh))
    .accessibility_label(crate::tr!(GroupRefresh))
    .small();
    let panel = panel.clone();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .px(metrics.space_lg())
                .pb(metrics.space_md())
                .child(
                    div()
                        .text_size(metrics.text_secondary())
                        .child(format!("{} · {count}", crate::tr!(GroupJoinRequests))),
                )
                .child(refresh),
        )
        .when(count == 0, |el| {
            el.child(
                div()
                    .p(metrics.space_lg())
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::tr!(GroupNoRequests)),
            )
        })
        .when(count > 0, |el| {
            el.child(
                uniform_list("group-request-rows", count, move |range, _, cx| {
                    range
                        .map(|i| {
                            let row = &requests[i];
                            let label = applicant_label(row);
                            let available =
                                label.is_some() && row.requested_at.is_some_and(|t| t > 0);
                            let name =
                                label.unwrap_or_else(|| crate::tr!(UnknownGroupMember).to_owned());
                            div()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .px(metrics.space_lg())
                                .gap(metrics.space_xs())
                                .h(metrics.rail_target() * 2.)
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(metrics.text_secondary())
                                        .child(name.clone()),
                                )
                                .child(if available {
                                    div().flex().gap(metrics.space_sm()).children(
                                        [true, false].map(|approve| {
                                            let command = GroupCommand::Review {
                                                jid: row.jid.clone(),
                                                requested_at: row.requested_at,
                                                approve,
                                            };
                                            let action = action_label(&command);
                                            command_button(
                                                SharedString::from(format!("review-{i}-{approve}")),
                                                &panel,
                                                command,
                                                disabled,
                                                &entity,
                                            )
                                            .small()
                                            .accessibility_label(format!("{action} · {name}"))
                                        }),
                                    )
                                } else {
                                    div()
                                        .text_size(metrics.text_small())
                                        .text_color(cx.theme().muted_foreground)
                                        .child(crate::tr!(GroupUnverifiedRequest))
                                })
                        })
                        .collect::<Vec<_>>()
                })
                .flex_1()
                .min_h_0()
                .w_full(),
            )
        })
}
