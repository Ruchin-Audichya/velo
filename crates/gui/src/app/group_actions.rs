//! Group administration belongs to the account and panel that requested it.
//! Sensitive replies never enter chat history or survive panel navigation.
use super::chat_actions::Irreversible;
use super::*;
use velo_core::{GroupApplication, GroupCommand, GroupReply, PostingBlock};

#[derive(Clone)]
pub(crate) struct GroupPanel {
    pub jid: String,
    pub actor: String,
    identity: Arc<()>,
    pub applications: Option<Arc<Vec<GroupApplication>>>,
}

impl GroupPanel {
    fn new(jid: &str, actor: &str) -> Self {
        Self {
            jid: jid.to_owned(),
            actor: actor.to_owned(),
            identity: Arc::new(()),
            applications: None,
        }
    }

    fn request_label(&self, command: &GroupCommand) -> Option<String> {
        let GroupCommand::Review {
            jid, requested_at, ..
        } = command
        else {
            return Some(String::new());
        };
        let timestamp = requested_at.filter(|t| *t > 0)?;
        let mut matches = self.applications.as_ref()?.iter().filter(|r| &r.jid == jid);
        let request = matches.next()?;
        if matches.next().is_some() || request.requested_at != Some(timestamp) {
            return None;
        }
        applicant_label(request)
    }
}

/// Do not use an opaque privacy ID as a number or give an anonymous person a
/// generic label on a destructive action.
pub(crate) fn applicant_label(request: &GroupApplication) -> Option<String> {
    let number = crate::views::contact_info::describe_address(&request.jid).0;
    let name = request
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (name, number) {
        (Some(name), Some(number)) if name != number => Some(format!("{name} ({number})")),
        (Some(name), _) => Some(name.to_owned()),
        (_, number) => number,
    }
}

pub(crate) fn action_label(command: &GroupCommand) -> &'static str {
    match command {
        GroupCommand::SetAnnouncement(true) | GroupCommand::SetLocked(true) => {
            crate::tr!(GroupAdminsOnly)
        }
        GroupCommand::SetAnnouncement(false) | GroupCommand::SetLocked(false) => {
            crate::tr!(GroupAllMembers)
        }
        GroupCommand::CopyInvite => crate::tr!(GroupCopyInvite),
        GroupCommand::ResetInvite => crate::tr!(GroupResetInvite),
        GroupCommand::ListApplications => crate::tr!(GroupJoinRequests),
        GroupCommand::Review { approve: true, .. } => crate::tr!(GroupApprove),
        GroupCommand::Review { approve: false, .. } => crate::tr!(Decline),
        GroupCommand::Leave => crate::tr!(GroupLeave),
    }
}

pub(super) fn confirmation(
    command: &GroupCommand,
    group: &str,
    subject: &str,
) -> (String, &'static str, &'static str) {
    let action = action_label(command);
    let (title, detail) = match command {
        GroupCommand::SetAnnouncement(_) => (
            crate::tr!(
                change_group_permission,
                crate::tr!(GroupSendMessages),
                action,
                group
            ),
            crate::tr!(MembershipConfirm),
        ),
        GroupCommand::SetLocked(_) => (
            crate::tr!(
                change_group_permission,
                crate::tr!(GroupEditInfo),
                action,
                group
            ),
            crate::tr!(MembershipConfirm),
        ),
        GroupCommand::ResetInvite => (
            crate::tr!(reset_group_invite, group),
            crate::tr!(GroupResetDetail),
        ),
        GroupCommand::Review { approve: true, .. } => (
            crate::tr!(approve_group_request, subject, group),
            crate::tr!(MembershipConfirm),
        ),
        GroupCommand::Review { approve: false, .. } => (
            crate::tr!(decline_group_request, subject, group),
            crate::tr!(MembershipConfirm),
        ),
        GroupCommand::Leave => (
            crate::tr!(leave_named_group, group),
            crate::tr!(GroupLeaveDetail),
        ),
        GroupCommand::CopyInvite | GroupCommand::ListApplications => {
            unreachable!("read-only operations never request confirmation")
        }
    };
    (title, detail, action)
}

impl WhatsAppApp {
    pub(crate) fn open_group_panel(&mut self, jid: &str, cx: &mut Context<Self>) {
        if !self.contact_info_open
            || self.selected_chat.as_deref() != Some(jid)
            || self.member_search.is_some()
            || !self.is_connected()
            || self.loading_members(jid)
        {
            return;
        }
        let Some(actor) = self.group_members(jid).and_then(|r| r.member_actor()) else {
            return;
        };
        self.group_panel = Some(GroupPanel::new(jid, actor));
        cx.notify();
    }

    pub(crate) fn close_group_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.group_panel
            && panel.applications.is_some()
        {
            panel.applications = None;
            // Leaving the queue while refreshing must not navigate back into it
            // when the reply arrives.
            panel.identity = Arc::new(());
        } else {
            self.group_panel = None;
        }
        window.focus(&self.root_focus, cx);
        cx.notify();
    }

    fn group_authority(
        &self,
        jid: &str,
        actor: &str,
        command: &GroupCommand,
    ) -> Option<&GroupPanel> {
        let page = self.group_panel.as_ref()?;
        let roster = self.group_members(jid)?;
        (self.is_connected()
            && self.contact_info_open
            && self.member_search.is_none()
            && self.selected_chat.as_deref() == Some(jid)
            && page.jid == jid
            && page.actor == actor
            && !self.loading_members(jid)
            && roster.allows_group_command(actor, command))
        .then_some(page)
    }

    pub(crate) fn begin_group_command(
        &mut self,
        jid: &str,
        actor: &str,
        command: GroupCommand,
        cx: &mut Context<Self>,
    ) {
        let Some(subject) = self
            .group_authority(jid, actor, &command)
            .and_then(|p| p.request_label(&command))
        else {
            return;
        };
        if command.is_read() {
            self.dispatch_group_command(jid.to_owned(), actor.to_owned(), command, cx);
        } else {
            self.begin_chat_confirmation(
                jid,
                Irreversible::Group {
                    actor: actor.to_owned(),
                    command,
                    subject,
                },
                cx,
            );
        }
    }

    pub(super) fn dispatch_group_command(
        &mut self,
        jid: String,
        actor: String,
        command: GroupCommand,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self
            .group_authority(&jid, &actor, &command)
            .filter(|p| p.request_label(&command).is_some())
        else {
            self.notify_user(crate::tr!(GroupOperationFailed), notices::Tone::Problem, cx);
            return;
        };
        let page = panel.identity.clone();
        let Some(client) = self.client.as_ref() else {
            self.notify_user(crate::tr!(GroupOperationFailed), notices::Tone::Problem, cx);
            return;
        };
        let response = client.group_command(jid.clone(), actor.clone(), command.clone());
        let token = Arc::new(());
        self.member_writes.insert(jid.clone(), token.clone());
        cx.notify();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            // A delayed reply must never pin the settings panel indefinitely.
            // Timeout cannot prove a mutation failed, so refresh rather than retry.
            let result =
                crate::platform::with_timeout(response, std::time::Duration::from_secs(30))
                    .await
                    .and_then(Result::ok)
                    .and_then(Result::ok);
            let _ = entity.update(cx, |app, cx| {
                if !app
                    .member_writes
                    .get(&jid)
                    .is_some_and(|t| Arc::ptr_eq(t, &token))
                {
                    return;
                }
                app.member_writes.remove(&jid);
                let current = app
                    .group_authority(&jid, &actor, &command)
                    .is_some_and(|p| Arc::ptr_eq(&page, &p.identity));
                if !command.is_read() {
                    app.finish_group_change(
                        &jid,
                        &command,
                        result == Some(GroupReply::Accepted),
                        current,
                        cx,
                    );
                } else if current {
                    match (command, result) {
                        // A user who switched away may now be working with a
                        // different clipboard. Never surprise them with a secret.
                        (GroupCommand::CopyInvite, Some(GroupReply::Invite(link)))
                            if app.window_focused
                                && !app.files_open
                                && !app.calls_open
                                && !app.showing_settings(cx) =>
                        {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
                            app.notify_user(crate::tr!(GroupLinkCopied), notices::Tone::Info, cx);
                        }
                        (GroupCommand::ListApplications, Some(GroupReply::Applications(rows))) => {
                            if let Some(panel) = &mut app.group_panel {
                                panel.applications = Some(Arc::new(rows));
                            }
                        }
                        _ => {
                            if let Some(panel) = &mut app.group_panel {
                                panel.applications = None;
                            }
                            app.notify_user(
                                crate::tr!(GroupOperationFailed),
                                notices::Tone::Problem,
                                cx,
                            );
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn finish_group_change(
        &mut self,
        jid: &str,
        command: &GroupCommand,
        accepted: bool,
        current: bool,
        cx: &mut Context<Self>,
    ) {
        let left = accepted && matches!(command, GroupCommand::Leave);
        if let Some(roster) = self.group_rosters.get_mut(jid) {
            // A lost acknowledgement can still mean the server applied the
            // change. Reload permissions instead of replaying an operation.
            roster.details = None;
            if left {
                roster.posting_blocked = Some(PostingBlock::NotMember);
                roster.posting_known = true;
                roster.members.clear();
            }
        }
        if !left {
            self.request_group_members(jid);
        }
        if !current {
            return;
        }
        if left {
            self.group_panel = None;
            self.contact_info_open = false;
            self.notify_user(crate::tr!(GroupLeft), notices::Tone::Info, cx);
            return;
        }
        if let Some(panel) = &mut self.group_panel {
            panel.applications = None;
        }
        if accepted {
            self.notify_user(crate::tr!(MembershipSuccess), notices::Tone::Info, cx);
        } else {
            self.notify_user(crate::tr!(GroupOperationFailed), notices::Tone::Problem, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_identifies_the_exact_request_without_disclosing_a_lid() {
        let mut page = GroupPanel::new("review@g.us", "1@lid");
        let command = GroupCommand::Review {
            jid: "2@lid".into(),
            requested_at: Some(101),
            approve: true,
        };
        let request = GroupApplication {
            jid: "2@lid".into(),
            requested_at: Some(101),
            name: Some("Sample".into()),
        };
        assert_eq!(page.request_label(&command), None);
        page.applications = Some(Arc::new(vec![request.clone()]));
        assert_eq!(page.request_label(&command).as_deref(), Some("Sample"));
        let title = confirmation(&command, "Studio", &page.request_label(&command).unwrap()).0;
        assert!(title.contains("Sample") && title.contains("Studio") && !title.contains("@lid"));
        for stale in [
            GroupApplication {
                requested_at: None,
                ..request.clone()
            },
            GroupApplication {
                requested_at: Some(102),
                ..request.clone()
            },
            GroupApplication {
                name: None,
                ..request.clone()
            },
            GroupApplication {
                name: Some(" ".into()),
                ..request.clone()
            },
        ] {
            page.applications = Some(Arc::new(vec![stale]));
            assert_eq!(page.request_label(&command), None);
        }
        page.applications = Some(Arc::new(vec![request.clone(), request]));
        assert_eq!(page.request_label(&command), None);
    }

    #[gpui::test]
    fn group_controls_bind_to_one_panel_actor_and_account(cx: &mut gpui::TestAppContext) {
        use velo_core::{GroupMember, GroupRoster, GroupSummary};
        let (mut visual, entity) = super::super::body::tests::connected_app_fixture(cx);
        let jid = "studio@g.us";
        let actor = "1@lid";
        visual.update(|window, cx| {
            entity.update(cx, |app, cx| {
                let mut chat = Chat::new(jid.into());
                chat.is_group = true;
                chat.name = "Studio".into();
                app.chats.push(Arc::new(chat));
                app.invalidate_chat_cache();
                app.group_rosters.insert(
                    jid.into(),
                    GroupRoster {
                        jid: jid.into(),
                        members: vec![GroupMember {
                            jid: actor.into(),
                            name: None,
                            phone: None,
                            is_self: true,
                            is_admin: true,
                        }],
                        posting_blocked: None,
                        details: Some(Box::new(GroupSummary {
                            description: None,
                            locked: false,
                            announce_only: false,
                            protected_members: vec![],
                        })),
                        posting_known: true,
                    },
                );
                app.select_chat(jid.into(), ChatOpen::ToCompose, window, cx);
                app.toggle_contact_info(cx);
                app.open_group_panel(jid, cx);
                assert!(
                    app.group_authority(jid, "2@lid", &GroupCommand::Leave)
                        .is_none()
                );
                assert!(
                    app.group_authority(jid, actor, &GroupCommand::SetLocked(false))
                        .is_none()
                );
                assert!(
                    app.group_authority(jid, actor, &GroupCommand::SetLocked(true))
                        .is_some()
                );
                app.begin_group_command(jid, actor, GroupCommand::ResetInvite, cx);
                assert!(app.cancel_chat_confirmation(cx));
                assert!(app.member_writes.is_empty());
            });
        });
        visual.run_until_parked();
        visual.update(|window, cx| window.draw(cx).clear(cx));
        assert!(visual.debug_bounds("group-settings").is_some());
        visual.update(|window, cx| {
            entity.update(cx, |app, cx| {
                let panel = app.group_panel.as_mut().unwrap();
                let generation = panel.identity.clone();
                panel.applications = Some(Arc::new(Vec::new()));
                app.close_overlay(window, cx);
                let panel = app.group_panel.as_ref().unwrap();
                assert!(!Arc::ptr_eq(&generation, &panel.identity));
                assert!(panel.applications.is_none());
                app.group_rosters.get_mut(jid).unwrap().members[0].is_admin = false;
                assert!(
                    app.group_authority(jid, actor, &GroupCommand::CopyInvite)
                        .is_none()
                );
                app.begin_group_command(jid, actor, GroupCommand::Leave, cx);
                assert!(app.cancel_chat_confirmation(cx));
                app.close_overlay(window, cx);
                assert!(app.group_panel.is_none() && app.contact_info_open);
                app.open_group_panel(jid, cx);
                app.finish_group_change(jid, &GroupCommand::Leave, true, true, cx);
                assert!(!app.contact_info_open && app.group_panel.is_none());
                assert_eq!(
                    app.group_members(jid).unwrap().posting_blocked,
                    Some(PostingBlock::NotMember)
                );
                assert!(app.find_chat(jid).is_some());
            });
        });
    }
}
