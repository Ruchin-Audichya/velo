//! Who is in a group.
//!
//! Separate from [`Chat::participants`](crate::Chat::participants), which is
//! not a roster and never was: that map is filled as senders are *seen*, so a
//! fifty-person group with one recent sender has one entry in it. This is the
//! membership list itself, as the account's own connection reports it, and it
//! is the only thing that may be counted or listed as "who is in here".

use serde::{Deserialize, Serialize};

/// The members of one group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupRoster {
    /// The group this describes.
    pub jid: String,
    /// Everyone in it, in the order the connection listed them, with this
    /// account's own entry marked rather than moved: where "You" goes in a
    /// line of names is the renderer's decision, not this type's.
    pub members: Vec<GroupMember>,
    /// Why this account cannot post here, when it cannot.
    ///
    /// Read together with [`posting_known`](Self::posting_known): `None` here
    /// is open only when that is true, and unknown otherwise. Absent on the
    /// wire for the same reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posting_blocked: Option<PostingBlock>,
    /// Only present when the account could read the current group's metadata.
    /// Older daemons and cached rosters have no settings to report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Box<GroupSummary>>,
    /// Whether the connection confirmed whether this account may post.
    ///
    /// Groups and channels hide the composer until this is true, so a cached
    /// routing list or a failed metadata query cannot leave a message box in a
    /// place where sending is refused. Absent on the wire means unconfirmed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub posting_known: bool,
}

/// Group information. Neither role flags nor these display values
/// authorize actions on the group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupSummary {
    /// The group's description, if set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether sending messages is restricted to admins.
    pub announce_only: bool,
    /// Whether editing group information is restricted to admins.
    pub locked: bool,
    /// Creator and super-admin addresses visible in this roster. Do not expose
    /// alternate phone addresses for participants identified by privacy IDs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protected_members: Vec<String>,
}

/// Why the message box is replaced by a line saying so, as WhatsApp does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostingBlock {
    /// The group's "Send messages: only admins" setting, and this account is
    /// not one of its admins.
    AdminsOnly,
    /// The account is no longer in the group: it left, or was removed.
    NotMember,
    /// A channel this account follows. Only its owner and admins post.
    ChannelFollower,
}

/// One member of a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupMember {
    /// How the group addresses them, which in a LID-addressed group is a LID
    /// and not a number.
    pub jid: String,
    /// What to call them, or `None` when nobody has ever said.
    ///
    /// Absent rather than filled with the number, for the reason
    /// [`ChatMessage::sender_name`](crate::ChatMessage::sender_name) is:
    /// drawing a stranger is the renderer's job, and a field that has already
    /// been given a number can never be improved by a name arriving later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Their number, ready to draw, when `jid` is a privacy ID that hides it
    /// and the server has told this account which number is behind it.
    ///
    /// Beside `name` rather than in it, so a front end can still tell a
    /// person somebody has named from one it only has a number for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    /// Whether this member is the account reading it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_self: bool,
    /// Whether they are one of the group's admins (its creator included).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_admin: bool,
}

impl GroupRoster {
    /// How many people are in the group.
    #[must_use]
    pub fn size(&self) -> usize {
        self.members.len()
    }
}

/// One WhatsApp membership mutation, subject to server approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParticipantChange {
    Add,
    Remove,
    Promote,
    Demote,
}

impl GroupRoster {
    /// Display hints alone are insufficient. The daemon also checks this
    /// predicate against fresh metadata and the active account before writing.
    pub fn admin_actor(&self) -> Option<&str> {
        self.details.as_ref()?;
        self.members
            .iter()
            .find(|m| m.is_self && m.is_admin)
            .map(|m| m.jid.as_str())
    }

    /// Restrict adding to an explicit, international telephone number. Never
    /// reinterpret an arbitrary member search, a LID, or a typo as a phone.
    pub fn permits_change(
        &self,
        actor: &str,
        participant: &str,
        change: ParticipantChange,
    ) -> bool {
        let Some(details) = &self.details else {
            return false;
        };
        if self.admin_actor() != Some(actor)
            || details.protected_members.iter().any(|p| p == participant)
        {
            return false;
        }
        let target = self.members.iter().find(|m| m.jid == participant);
        match (target, change) {
            (None, ParticipantChange::Add) => {
                let Some(digits) = participant.strip_suffix("@s.whatsapp.net") else {
                    return false;
                };
                (8..=15).contains(&digits.len())
                    && !digits.starts_with('0')
                    && digits.bytes().all(|c| c.is_ascii_digit())
            }
            (Some(m), action) if !m.is_self => match action {
                ParticipantChange::Add => false,
                ParticipantChange::Promote => !m.is_admin,
                ParticipantChange::Demote => m.is_admin,
                ParticipantChange::Remove => true,
            },
            _ => false,
        }
    }
}

/// A group operation requested by an identified member. A permission action
/// names just one setting so another administrator's unrelated edit survives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupCommand {
    SetAnnouncement(bool),
    SetLocked(bool),
    CopyInvite,
    ResetInvite,
    ListApplications,
    Review {
        jid: String,
        requested_at: Option<u64>,
        approve: bool,
    },
    Leave,
}

impl GroupCommand {
    pub fn is_read(&self) -> bool {
        matches!(self, Self::CopyInvite | Self::ListApplications)
    }
}

/// A join request as visible to this group administrator. Keep the original
/// request time so an old dialog cannot approve a newer request by that JID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupApplication {
    pub jid: String,
    pub requested_at: Option<u64>,
    pub name: Option<String>,
}

/// A private, correlated response. Invite links and applicants never appear in
/// logs, history snapshots or the general session event stream.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupReply {
    Accepted,
    Invite(String),
    Applications(Vec<GroupApplication>),
}

impl std::fmt::Debug for GroupReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Accepted => "Accepted",
            Self::Invite(_) => "Invite([redacted])",
            Self::Applications(_) => "Applications([redacted])",
        })
    }
}

impl GroupRoster {
    pub fn member_actor(&self) -> Option<&str> {
        self.details.as_ref()?;
        let mut own = self.members.iter().filter(|m| m.is_self);
        let actor = own.next()?;
        (own.next().is_none() && !actor.jid.is_empty()).then_some(actor.jid.as_str())
    }

    pub fn allows_group_command(&self, actor: &str, command: &GroupCommand) -> bool {
        let Some(details) = &self.details else {
            return false;
        };
        if self.member_actor() != Some(actor) || !self.jid.ends_with("@g.us") {
            return false;
        }
        match command {
            GroupCommand::Leave => true,
            _ if self.admin_actor() != Some(actor) => false,
            GroupCommand::SetAnnouncement(value) => details.announce_only != *value,
            GroupCommand::SetLocked(value) => details.locked != *value,
            GroupCommand::Review {
                jid, requested_at, ..
            } => {
                requested_at.is_some_and(|time| time > 0)
                    && !jid.is_empty()
                    && !self.members.iter().any(|m| &m.jid == jid)
            }
            GroupCommand::CopyInvite
            | GroupCommand::ResetInvite
            | GroupCommand::ListApplications => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GroupCommand, GroupMember, GroupRoster, GroupSummary, ParticipantChange::*};

    #[test]
    fn group_controls_need_current_metadata_and_the_confirming_account() {
        use GroupCommand::*;
        let actor = "10@lid";
        let mut roster = GroupRoster {
            jid: "123@g.us".into(),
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
                announce_only: true,
                locked: false,
                protected_members: Vec::new(),
            })),
            posting_known: true,
        };
        let review = |jid: &str, requested_at: Option<u64>| Review {
            jid: jid.into(),
            requested_at,
            approve: true,
        };
        let commands = [
            SetAnnouncement(false),
            SetLocked(true),
            CopyInvite,
            ResetInvite,
            ListApplications,
            review("20@lid", Some(4)),
        ];
        for command in &commands {
            assert!(roster.allows_group_command(actor, command));
            assert!(!roster.allows_group_command("other@lid", command));
        }
        for invalid in [
            SetAnnouncement(true),
            SetLocked(false),
            review(actor, Some(4)),
            review("20@lid", None),
            review("20@lid", Some(0)),
        ] {
            assert!(!roster.allows_group_command(actor, &invalid));
        }
        roster.members[0].is_admin = false;
        for command in &commands {
            assert!(!roster.allows_group_command(actor, command));
        }
        assert!(roster.allows_group_command(actor, &Leave));
        assert!(!roster.allows_group_command("other@lid", &Leave));
        roster.members[0].is_admin = true;
        roster.members.push(roster.members[0].clone());
        assert!(!roster.allows_group_command(actor, &CopyInvite));
        roster.members.pop();
        roster.details = None;
        assert!(!roster.allows_group_command(actor, &Leave));
        assert!(!roster.allows_group_command(actor, &ListApplications));
    }

    #[test]
    fn admin_actions_fail_closed_on_stale_roles_accounts_and_invalid_targets() {
        let member = |jid: &str, is_self, is_admin| GroupMember {
            jid: jid.into(),
            name: None,
            phone: None,
            is_self,
            is_admin,
        };
        let actor = "10@lid";
        let participant = "20@lid";
        let owner = "30@lid";
        let number = "12025550123@s.whatsapp.net";
        let mut roster = GroupRoster {
            jid: "123@g.us".into(),
            members: vec![
                member(actor, true, true),
                member(participant, false, false),
                member(owner, false, true),
            ],
            posting_blocked: None,
            details: Some(Box::new(GroupSummary {
                description: None,
                announce_only: true,
                locked: true,
                protected_members: vec![owner.into()],
            })),
            posting_known: true,
        };
        assert!(roster.permits_change(actor, participant, Promote));
        assert!(roster.permits_change(actor, participant, Remove));
        assert!(!roster.permits_change(actor, participant, Demote));
        assert!(roster.permits_change(actor, number, Add));
        for invalid in [
            "555",
            "0@s.whatsapp.net",
            "12025550123@lid",
            "1x2025550123@s.whatsapp.net",
        ] {
            assert!(!roster.permits_change(actor, invalid, Add));
        }
        for action in [Add, Promote, Demote, Remove] {
            assert!(!roster.permits_change(actor, actor, action));
            assert!(!roster.permits_change(actor, owner, action));
            assert!(!roster.permits_change(owner, participant, action));
        }
        roster.members[1].is_admin = true;
        assert!(!roster.permits_change(actor, participant, Promote));
        assert!(roster.permits_change(actor, participant, Demote));
        roster.members[0].is_admin = false;
        assert!(!roster.permits_change(actor, participant, Remove));
        roster.members[0].is_admin = true;
        roster.details = None;
        assert!(!roster.permits_change(actor, participant, Remove));
    }
}
