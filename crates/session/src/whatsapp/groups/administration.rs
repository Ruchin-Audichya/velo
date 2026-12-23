//! Interactive group operations. Bind each confirmation to one live session,
//! one group and one account. Never include server errors containing invite
//! codes, phone aliases or other request metadata in a GUI reply.

use std::sync::Arc;

use velo_core::{GroupApplication, GroupCommand, GroupReply};
use whatsapp_rust::wacore::iq::groups::MembershipRequest;
use whatsapp_rust::wacore_binary::jid::{Jid, JidExt as _};

use super::live_roster;
use crate::exec::Task;
use crate::whatsapp::{Session, SessionSlot, WhatsAppClient};

const CHANGED: &str = "Group access or membership changed";
const UNCONFIRMED: &str = "Group operation unconfirmed";

async fn ensure_current(slot: &SessionSlot, live: &Arc<Session>) -> Result<(), String> {
    if slot
        .lock()
        .await
        .as_ref()
        .is_some_and(|current| Arc::ptr_eq(current, live))
    {
        Ok(())
    } else {
        Err(CHANGED.into())
    }
}

// The API accepts a JID, with no timestamp parameter. Re-read the queue as
// close as possible to submission. A missing time never proves a match.
fn current_request(
    requests: &[MembershipRequest],
    jid: &str,
    requested_at: Option<u64>,
) -> Option<Jid> {
    let time = requested_at.filter(|time| *time != 0)?;
    let mut matching = requests.iter().filter(|r| r.jid.to_non_ad_string() == jid);
    let request = matching.next()?;
    (matching.next().is_none()
        && request.request_time == Some(time)
        && (request.jid.is_pn() || request.jid.is_lid()))
    .then(|| request.jid.clone())
}

fn confirmed<'a>(mut answers: impl Iterator<Item = (&'a Jid, bool)>, applicant: &Jid) -> bool {
    matches!(answers.next(), Some((jid,true)) if jid.to_non_ad_string()==applicant.to_non_ad_string())
        && answers.next().is_none()
}

fn valid_invite(url: &str) -> bool {
    url.strip_prefix("https://chat.whatsapp.com/")
        .is_some_and(|code| {
            !code.is_empty()
                && code.len() <= 128
                && code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
}

impl WhatsAppClient {
    /// Recheck the authoritative metadata even for sensitive reads. Reads and
    /// writes use the very same client without holding a lock over network I/O.
    pub fn group_command(
        &self,
        group_jid: String,
        actor: String,
        command: GroupCommand,
    ) -> Task<Result<GroupReply, String>> {
        let ui = self.ui_sender.clone();
        let session = self.session.clone();
        self.exec.spawn(async move {
            let group = group_jid.parse::<Jid>().map_err(|_| CHANGED)?;
            if !group.is_group() || group.to_non_ad_string() != group_jid {
                return Err(CHANGED.into());
            }
            let live = session.lock().await.clone().ok_or(CHANGED)?;
            let roster = live_roster(&live.client, &group, None)
                .await
                .map_err(|_| CHANGED)?;
            if !roster.allows_group_command(&actor, &command) {
                return Err(CHANGED.into());
            }
            ensure_current(&session, &live).await?;
            let groups = live.client.groups();
            let reply = match command {
                GroupCommand::CopyInvite => {
                    let url = groups
                        .get_invite_link(&group, false)
                        .await
                        .map_err(|_| UNCONFIRMED)?;
                    if !valid_invite(&url) {
                        return Err(UNCONFIRMED.into());
                    }
                    GroupReply::Invite(url)
                }
                GroupCommand::ListApplications => {
                    let requests = groups
                        .get_membership_requests(&group)
                        .await
                        .map_err(|_| UNCONFIRMED)?;
                    let mut applicants = Vec::with_capacity(requests.len());
                    for request in requests {
                        let name = live.names.labelled(&live.client, &request.jid, None).await;
                        applicants.push(GroupApplication {
                            jid: request.jid.to_non_ad_string(),
                            requested_at: request.request_time.filter(|t| *t > 0),
                            name,
                        });
                    }
                    GroupReply::Applications(applicants)
                }
                GroupCommand::Review {
                    jid,
                    requested_at,
                    approve,
                } => {
                    let requests = groups
                        .get_membership_requests(&group)
                        .await
                        .map_err(|_| UNCONFIRMED)?;
                    let participant =
                        current_request(&requests, &jid, requested_at).ok_or(CHANGED)?;
                    if participant.is_lid()
                        && live
                            .names
                            .labelled(&live.client, &participant, None)
                            .await
                            .is_none()
                    {
                        return Err(CHANGED.into());
                    }
                    ensure_current(&session, &live).await?;
                    let target = std::slice::from_ref(&participant);
                    let answers = if approve {
                        groups.approve_membership_requests(&group, target).await
                    } else {
                        groups.reject_membership_requests(&group, target).await
                    }
                    .map_err(|_| UNCONFIRMED)?;
                    if !confirmed(
                        answers.iter().map(|answer| (&answer.jid, answer.is_ok())),
                        &participant,
                    ) {
                        return Err(UNCONFIRMED.into());
                    }
                    GroupReply::Accepted
                }
                GroupCommand::SetAnnouncement(value) => {
                    groups
                        .set_announce(&group, value)
                        .await
                        .map_err(|_| UNCONFIRMED)?;
                    GroupReply::Accepted
                }
                GroupCommand::SetLocked(value) => {
                    groups
                        .set_locked(&group, value)
                        .await
                        .map_err(|_| UNCONFIRMED)?;
                    GroupReply::Accepted
                }
                GroupCommand::ResetInvite => {
                    // Replacing a link must not put the new secret on the clipboard.
                    groups
                        .get_invite_link(&group, true)
                        .await
                        .map_err(|_| UNCONFIRMED)?;
                    GroupReply::Accepted
                }
                GroupCommand::Leave => {
                    super::leave_confirmed(&live.client, &group)
                        .await
                        .map_err(|_| UNCONFIRMED)?;
                    ensure_current(&session, &live).await?;
                    live.resolve_chat_names.group_changed(&group, false);
                    let _ = ui.send(velo_core::UiEvent::GroupMembershipChanged {
                        jid: group_jid,
                        joined: false,
                    });
                    GroupReply::Accepted
                }
            };
            ensure_current(&session, &live).await?;
            Ok(reply)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_applicant_must_match_one_current_timestamped_request() {
        let jid = "42@lid";
        let request = |time| MembershipRequest {
            jid: jid.parse().unwrap(),
            request_time: time,
        };
        let fresh = [request(Some(12))];
        assert_eq!(
            current_request(&fresh, jid, Some(12)).unwrap().to_string(),
            jid
        );
        assert!(current_request(&fresh, "43@lid", Some(12)).is_none());
        assert!(current_request(&fresh, jid, Some(11)).is_none());
        assert!(current_request(&[request(None)], jid, None).is_none());
        assert!(current_request(&[request(Some(0))], jid, Some(0)).is_none());
        assert!(current_request(&[request(Some(12)), request(Some(13))], jid, Some(12)).is_none());
        assert!(current_request(&[], jid, Some(12)).is_none());
    }

    #[test]
    fn a_successful_stanza_is_not_a_successful_membership_change() {
        let jid: Jid = "42@lid".parse().unwrap();
        let other: Jid = "43@lid".parse().unwrap();
        assert!(confirmed([(&jid, true)].into_iter(), &jid));
        assert!(!confirmed(std::iter::empty(), &jid));
        assert!(!confirmed([(&jid, false)].into_iter(), &jid));
        assert!(!confirmed([(&other, true)].into_iter(), &jid));
        assert!(!confirmed([(&jid, true), (&other, true)].into_iter(), &jid));
    }

    #[test]
    fn only_a_whatsapp_invite_can_reach_the_clipboard() {
        assert!(valid_invite("https://chat.whatsapp.com/Synthetic_42-a"));
        for url in [
            "https://chat.whatsapp.com/",
            "https://chat.whatsapp.com.example.invalid/a",
            "https://chat.whatsapp.com/a/b",
            "https://chat.whatsapp.com/a\nextra",
        ] {
            assert!(!valid_invite(url));
        }
    }
}
