//! Who is in a group, for the surfaces that name them.
//!
//! The membership list is not something this side can derive. A chat's
//! `participants` map fills as senders are *seen*, so it answers "who has
//! spoken here lately" and nothing else — a fifty-person group with one
//! recent sender has one entry in it, and the header that once counted them
//! said "1 members".
//!
//! The connection is what knows, and it already does: the library keeps a
//! participant list per group because the *send* path needs one, patches it
//! as membership notifications arrive, and invalidates it when the server
//! says its snapshot is stale. That list is what this asks for.

mod administration;

use whatsapp_rust::features::NewsletterRole;
use whatsapp_rust::wacore_binary::jid::{Jid, JidExt as _};

use velo_core::{GroupMember, GroupRoster, GroupSummary, PostingBlock};

use super::WhatsAppClient;
use super::history::own_jids;
use crate::exec::Task;

/// Persist the row before requesting a scoped subject lookup. This also
/// works for groups with no messages and no participant notice yet.
pub(super) async fn materialize_group(
    store: &velo_chat_store::ChatStore,
    signal: &super::chat_names::ChatNameResolveSignal,
    group: &Jid,
    at_ms: i64,
) {
    if let Err(e) = store.group_joined(group, at_ms) {
        log::warn!("could not queue joined group: {e}");
        return;
    }
    if let Some(name) = signal.take_subject(group) {
        let _ = store.set_chat_name(group, name);
    }
    if let Err(e) = store.flush().await {
        log::warn!("could not commit joined group: {e}");
        return;
    }
    signal.request_forced([group.to_string()]);
}

pub(super) fn own_membership_change(
    action: &wacore::stanza::groups::GroupNotificationAction,
    mine: &[String],
) -> Option<bool> {
    use wacore::stanza::groups::GroupNotificationAction as Action;
    let joined = match action {
        Action::Create { .. } => return Some(true),
        Action::Add { .. } => true,
        Action::Remove { .. } => false,
        _ => return None,
    };
    crate::group_notice::participants_of(action)
        .iter()
        .any(|p| {
            [Some(&p.jid), p.lid.as_ref(), p.phone_number.as_ref()]
                .into_iter()
                .flatten()
                .any(|alias| mine.contains(&alias.to_non_ad_string()))
        })
        .then_some(joined)
}

/// The leave IQ acknowledgement has no membership payload. Check the
/// participating overview before publishing success, allowing propagation
/// once without replaying the mutation or downloading any participant lists.
async fn leave_confirmed(
    client: &std::sync::Arc<whatsapp_rust::Client>,
    group: &Jid,
) -> Result<(), String> {
    let groups = client.groups();
    let sent = groups.leave(group).await;
    for attempt in 0..2 {
        if attempt == 1 {
            crate::exec::sleep(std::time::Duration::from_secs(1)).await;
        }
        match groups.list_participating().await {
            Ok(list) if !list.iter().any(|entry| entry.id == *group) => return Ok(()),
            Ok(_) => {}
            Err(_) => return sent.map_err(|e| e.to_string()),
        }
    }
    Err("WhatsApp still lists this account as a group member".to_owned())
}

enum RosterRead {
    CacheOnly,
    AllowNetwork,
}

/// Why this account may not post in a group, from the facts its metadata
/// gives. Not being in it outranks the admins-only setting: a former member
/// is not waiting on an admin.
fn posting_block(announce_only: bool, in_group: bool, self_admin: bool) -> Option<PostingBlock> {
    if !in_group {
        Some(PostingBlock::NotMember)
    } else if announce_only && !self_admin {
        Some(PostingBlock::AdminsOnly)
    } else {
        None
    }
}

/// Confirmed posting state from metadata that answered.
fn posting_state(
    announce_only: bool,
    in_group: bool,
    self_admin: bool,
) -> (bool, Option<PostingBlock>) {
    (true, posting_block(announce_only, in_group, self_admin))
}

/// Posting state that nobody has confirmed yet. The window treats this as
/// "checking" and keeps the composer hidden.
fn unknown_posting_state() -> (bool, Option<PostingBlock>) {
    (false, None)
}

/// A channel's posting state from the role the server reported.
fn channel_posting_state(role: Option<NewsletterRole>) -> (bool, Option<PostingBlock>) {
    match role {
        Some(NewsletterRole::Owner | NewsletterRole::Admin) => (true, None),
        _ => (true, Some(PostingBlock::ChannelFollower)),
    }
}

/// A channel has no member list to give, only this account's role in it.
async fn channel_roster(
    client: &std::sync::Arc<whatsapp_rust::Client>,
    channel: Jid,
    source: RosterRead,
) -> GroupRoster {
    let (posting_known, posting_blocked) = match source {
        RosterRead::AllowNetwork => match client.newsletter().get_metadata(&channel).await {
            Ok(meta) => channel_posting_state(meta.role),
            Err(error) => {
                log::debug!("this account's role in a channel is unknown: {error}");
                unknown_posting_state()
            }
        },
        RosterRead::CacheOnly => unknown_posting_state(),
    };
    GroupRoster {
        jid: channel.to_string(),
        members: Vec::new(),
        details: None,
        posting_blocked,
        posting_known,
    }
}

/// Whether the account's own PN or LID appears among the participants.
fn participants_include_self(
    participants: &[whatsapp_rust::features::GroupParticipant],
    mine: &[String],
) -> bool {
    participants.iter().any(|participant| {
        [
            Some(&participant.jid),
            participant.lid.as_ref(),
            participant.phone_number.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(|alias| mine.contains(&alias.to_non_ad_string()))
    })
}

/// Fetch authoritative membership for online reads and preflight checks.
async fn live_roster(
    client: &std::sync::Arc<whatsapp_rust::Client>,
    group: &Jid,
    adding: Option<&str>,
) -> Result<GroupRoster, String> {
    live_roster_with_pairs(client, group, adding)
        .await
        .map(|(roster, _)| roster)
}

/// [`live_roster`], and the LID/number pairs the server listed beside it.
///
/// The server decides who may see a number: a member whose number is hidden
/// from this account arrives without one, and no pair is made for them. The
/// pairs stay out of the roster itself, whose addresses are what membership
/// commands are checked against, and never appear in an error.
async fn live_roster_with_pairs(
    client: &std::sync::Arc<whatsapp_rust::Client>,
    group: &Jid,
    adding: Option<&str>,
) -> Result<(GroupRoster, Vec<(String, String)>), String> {
    let meta = client
        .groups()
        .fetch_metadata(group)
        .await
        .map_err(|e| e.to_string())?;
    if meta.id.to_non_ad_string() != group.to_non_ad_string() {
        return Err("Unexpected group metadata".into());
    }
    let mine = own_jids(client);
    let owner = meta.creator.as_ref().map(|jid| jid.to_non_ad_string());
    let mut protected_members = Vec::new();
    let mut pairs = Vec::new();
    let mut members = Vec::with_capacity(meta.participants.len());
    for p in &meta.participants {
        let mut is_self = false;
        let mut protected = p.is_super_admin();
        for alias in [Some(&p.jid), p.lid.as_ref(), p.phone_number.as_ref()]
            .into_iter()
            .flatten()
        {
            let address = alias.to_non_ad_string();
            is_self |= mine.contains(&address);
            protected |= owner.as_ref() == Some(&address);
            if adding == Some(address.as_str()) {
                return Err("Member already present".into());
            }
        }
        if p.jid.is_lid()
            && let Some(pn) = p.phone_number.as_ref().filter(|pn| pn.is_pn())
        {
            pairs.push((p.jid.user.to_string(), pn.user.to_string()));
        }
        let jid = p.jid.to_non_ad_string();
        if protected {
            protected_members.push(jid.clone());
        }
        members.push(GroupMember {
            jid,
            name: None,
            phone: None,
            is_self,
            is_admin: p.is_admin() || p.is_super_admin(),
        });
    }
    let in_group = members.iter().any(|m| m.is_self);
    let self_admin = members.iter().any(|m| m.is_self && m.is_admin);
    let (posting_known, posting_blocked) =
        posting_state(meta.is_announcement, in_group, self_admin);
    let roster = GroupRoster {
        jid: group.to_string(),
        members,
        posting_blocked,
        details: in_group.then(|| {
            Box::new(GroupSummary {
                description: meta.description,
                announce_only: meta.is_announcement,
                locked: meta.is_locked,
                protected_members,
            })
        }),
        posting_known,
    };
    Ok((roster, pairs))
}

/// Keep the pairs a member list came with, and redraw what was waiting.
///
/// Only pairs this session had no number for are written, so opening a group
/// again costs neither a write nor a reload.
async fn learn_pairs(
    live: &super::Session,
    pairs: Vec<(String, String)>,
    reload: &tokio::sync::Notify,
) {
    let mut fresh = Vec::new();
    for (lid, pn) in pairs {
        if !live
            .names
            .identity(&live.client, &Jid::lid(lid.as_str()))
            .await
            .has_phone
        {
            fresh.push((lid, pn));
        }
    }
    if fresh.is_empty() {
        return;
    }
    match live
        .client
        .add_lid_pn_mappings(
            fresh.clone(),
            whatsapp_rust::lid_pn_cache::LearningSource::Other,
        )
        .await
    {
        Ok(_) => {
            // The same person may already hold rows under both addresses.
            if let Err(error) = live.chat_store.reconcile_message_mappings(&fresh) {
                log::warn!("could not queue message identity reconciliation: {error}");
            }
            live.names.forget();
            reload.notify_one();
        }
        Err(error) => log::warn!("could not keep the numbers of a group's members: {error}"),
    }
}

impl WhatsAppClient {
    /// Everyone in `jid`, named the way every other surface names them.
    ///
    /// Use the server's current list and roles online. Retain the routing
    /// cache as a read-only fallback when metadata is unavailable.
    ///
    /// Names come from the [`NameBook`](crate::names::NameBook) like a
    /// bubble's do, so the same person is not "Ana" over their message and a
    /// number in the line above it. A member nobody has ever named is
    /// returned nameless: drawing a stranger is the renderer's job, here for
    /// the reason it is everywhere else in this crate.
    pub fn group_roster(&self, jid: String) -> Task<Result<GroupRoster, String>> {
        self.group_roster_from(jid, RosterRead::AllowNetwork)
    }

    /// Read durable membership without a routing lookup or network fallback.
    pub fn cached_group_roster(&self, jid: String) -> Task<Result<GroupRoster, String>> {
        self.group_roster_from(jid, RosterRead::CacheOnly)
    }

    fn group_roster_from(
        &self,
        jid: String,
        source: RosterRead,
    ) -> Task<Result<GroupRoster, String>> {
        let session = self.session.clone();
        let reload = self.reload.clone();
        self.exec.spawn(async move {
            let group: Jid = jid.parse().map_err(|_| "not a chat address".to_string())?;
            if group.is_newsletter() {
                let Some(live) = session.lock().await.clone() else {
                    return Err("no session yet".to_string());
                };
                return Ok(channel_roster(&live.client, group, source).await);
            }
            if !group.is_group() {
                return Err("not a group".to_string());
            }
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            if matches!(source, RosterRead::AllowNetwork)
                && let Ok((mut roster, pairs)) =
                    live_roster_with_pairs(&live.client, &group, None).await
            {
                learn_pairs(&live, pairs, &reload).await;
                super::group_ticks::ensure_members(&live.client, &live.names, &group);
                for member in &mut roster.members {
                    if !member.is_self
                        && let Ok(jid) = member.jid.parse::<Jid>()
                    {
                        member.name = live.names.known(&live.client, &jid, None).await;
                        member.phone = live.names.phone_behind(&live.client, &jid).await;
                    }
                }
                return Ok(roster);
            }
            let info = match source {
                RosterRead::AllowNetwork => live
                    .client
                    .groups()
                    .routing_info(&group)
                    .await
                    .map_err(|error| error.to_string())?,
                RosterRead::CacheOnly => {
                    let bytes = live
                        .client
                        .persistence_manager()
                        .backend()
                        .get_group_metadata(&group.to_string())
                        .await
                        .map_err(|error| error.to_string())?
                        .ok_or("Group members are not cached locally; WhatsApp is offline")?;
                    std::sync::Arc::new(
                        serde_json::from_slice::<wacore::client::context::GroupRoutingInfo>(&bytes)
                            .map_err(|error| error.to_string())?,
                    )
                }
            };
            // Both of this account's addresses, because a group addresses its
            // members by LID or by number depending on how it was created,
            // and "You" has to be recognised under either.
            let mine = own_jids(&live.client);
            let mut members = Vec::with_capacity(info.participants.len());
            for participant in &info.participants {
                let is_self = mine.contains(&participant.to_non_ad_string());
                // Not looked up for this account: it is drawn as "You", and
                // asking would put the owner's own address-book entry — or
                // their number — in a line about everybody else.
                let (name, phone) = if is_self {
                    (None, None)
                } else {
                    (
                        live.names.known(&live.client, participant, None).await,
                        live.names.phone_behind(&live.client, participant).await,
                    )
                };
                members.push(GroupMember {
                    jid: participant.to_string(),
                    name,
                    phone,
                    is_self,
                    is_admin: false,
                });
            }
            // The routing list says who is in the group, never who may post,
            // and it is all that is left when the authoritative metadata
            // could not be read: the answer stays unknown rather than
            // pretending posting is open.
            Ok(GroupRoster {
                jid: group.to_string(),
                members,
                posting_blocked: None,
                details: None,
                posting_known: false,
            })
        })
    }

    /// Every group this account participates in, by subject.
    ///
    /// The participating query always reaches the server, so there is no
    /// cached variant to opt out of and no refresh flag to honour: listing is
    /// the refresh.
    pub fn list_groups(&self) -> Task<Result<Vec<GroupListEntry>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let participating = live
                .client
                .groups()
                .list_participating()
                .await
                .map_err(|e| e.to_string())?;
            let mut groups: Vec<GroupListEntry> = participating
                .into_iter()
                .map(|meta| GroupListEntry {
                    jid: meta.id.to_string(),
                    subject: meta.subject.unwrap_or_default(),
                    participant_count: meta.participant_count.unwrap_or_default() as usize,
                })
                .collect();
            groups.sort_by(|a, b| a.subject.cmp(&b.subject));
            Ok(groups)
        })
    }

    /// Full metadata for one group: subject, description, owner, roles.
    pub fn get_group_info(&self, group_jid: String) -> Task<Result<GroupDetails, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let group: Jid = group_jid
                .parse()
                .map_err(|_| "not a group address".to_string())?;
            if !group.is_group() {
                return Err("not a group".to_string());
            }
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let meta = live
                .client
                .groups()
                .fetch_metadata(&group)
                .await
                .map_err(|e| e.to_string())?;
            let is_member = participants_include_self(&meta.participants, &own_jids(&live.client));
            Ok(GroupDetails {
                jid: meta.id.to_string(),
                subject: meta.subject.unwrap_or_default(),
                description: meta.description,
                owner_jid: meta.creator.map(|j| j.to_string()),
                participant_count: meta.participants.len(),
                participants: meta
                    .participants
                    .iter()
                    .map(|p| GroupParticipantView {
                        jid: p.jid.to_string(),
                        is_admin: p.is_admin(),
                        is_superadmin: p.is_super_admin(),
                    })
                    .collect(),
                announce_only: meta.is_announcement,
                locked: meta.is_locked,
                is_member,
            })
        })
    }

    /// Create a group with phone numbers or JIDs as initial participants.
    ///
    /// Returns the new group's JID. Bare digit strings are read as phone
    /// numbers, like the CLI documents them.
    pub fn create_group(
        &self,
        subject: String,
        participants: Vec<String>,
    ) -> Task<Result<String, String>> {
        use whatsapp_rust::wacore::iq::groups::{GroupCreateOptions, GroupParticipantOptions};

        let session = self.session.clone();
        self.exec.spawn(async move {
            if subject.is_empty() {
                return Err("group subject must not be empty".to_string());
            }
            let mut options = Vec::with_capacity(participants.len());
            for raw in &participants {
                let jid = parse_participant(raw)?;
                options.push(GroupParticipantOptions::new(jid));
            }
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let created = live
                .client
                .groups()
                .create_group(GroupCreateOptions::new(subject).with_participants(options))
                .await
                .map_err(|e| e.to_string())?;
            Ok(created.metadata.id.to_string())
        })
    }

    /// Rename a group (its subject/topic).
    pub fn set_group_topic(&self, group_jid: String, topic: String) -> Task<Result<(), String>> {
        use whatsapp_rust::wacore::iq::groups::GroupSubject;

        let session = self.session.clone();
        self.exec.spawn(async move {
            let group: Jid = group_jid
                .parse()
                .map_err(|_| "not a group address".to_string())?;
            let subject = GroupSubject::new(topic).map_err(|e| e.to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            live.client
                .groups()
                .set_subject(&group, subject)
                .await
                .map_err(|e| e.to_string())
        })
    }

    /// Replace a group's description. An empty description clears it.
    pub fn set_group_description(
        &self,
        group_jid: String,
        description: String,
    ) -> Task<Result<(), String>> {
        use whatsapp_rust::features::PreviousDescription;
        use whatsapp_rust::wacore::iq::groups::GroupDescription;

        let session = self.session.clone();
        self.exec.spawn(async move {
            let group: Jid = group_jid
                .parse()
                .map_err(|_| "not a group address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let description = if description.is_empty() {
                None
            } else {
                Some(GroupDescription::new(description).map_err(|e| e.to_string())?)
            };
            live.client
                .groups()
                .set_description(&group, description, PreviousDescription::Resolve)
                .await
                .map_err(|e| e.to_string())
        })
    }

    /// Add, remove, promote or demote one participant.
    ///
    /// Returns how many of the server's per-participant answers succeeded:
    /// membership changes are partial by nature, and a bare unit would hide
    /// the half that did not apply.
    ///
    /// One participant per call, so no success at all is a failure, not an
    /// empty success: the server accepted the stanza and refused the change,
    /// and the refusal reason is what the caller needs. The daemon's answer
    /// used to discard the count and reply `Ack`, which told the CLI that
    /// adding somebody worked when the group had refused them.
    pub fn manage_group_participant(
        &self,
        group_jid: String,
        participant_jid: String,
        action: ParticipantChange,
    ) -> Task<Result<usize, String>> {
        self.change_participant(group_jid, participant_jid, action, None)
    }

    /// A desktop confirmation is valid only for the account that saw it.
    /// Check fresh roles on the same live client used for the write.
    pub fn administer_member(
        &self,
        group: String,
        actor: String,
        participant: String,
        action: ParticipantChange,
    ) -> Task<Result<(), String>> {
        let task = self.change_participant(group, participant, action, Some(actor));
        self.exec
            .spawn(async move { task.await.map_err(|e| e.to_string())?.map(|_| ()) })
    }

    fn change_participant(
        &self,
        group_jid: String,
        participant_jid: String,
        action: ParticipantChange,
        actor: Option<String>,
    ) -> Task<Result<usize, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let group: Jid = group_jid
                .parse()
                .map_err(|_| "not a group address".to_string())?;
            let participant = parse_participant(&participant_jid)?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            if let Some(actor) = &actor {
                if !group.is_group() || !(participant.is_pn() || participant.is_lid())
                    || participant.to_non_ad_string() != participant_jid {
                    return Err("Invalid group or member address".into());
                }
                let adding = (action == ParticipantChange::Add).then_some(participant_jid.as_str());
                let roster = live_roster(&live.client, &group, adding).await?;
                if !roster.permits_change(actor, &participant_jid, action) {
                    return Err("Group membership or permissions changed".into());
                }
            }
            let groups = live.client.groups();
            let answers = match action {
                ParticipantChange::Add => groups
                    .add_participants(&group, &[participant])
                    .await
                    .map_err(|e| e.to_string())?,
                ParticipantChange::Remove => groups
                    .remove_participants(&group, &[participant])
                    .await
                    .map_err(|e| e.to_string())?,
                ParticipantChange::Promote => groups
                    .promote_participants(&group, &[participant])
                    .await
                    .map_err(|e| e.to_string())?,
                ParticipantChange::Demote => groups
                    .demote_participants(&group, &[participant])
                    .await
                    .map_err(|e| e.to_string())?,
            };
            let applied = answers.iter().filter(|a| a.is_ok()).count();
            if applied == 0 {
                if actor.is_some() {
                    // An invitation token in a refusal is not a display string.
                    return Err("Group did not approve this change".into());
                }
                // Each field is the server's own word for why, and any of them
                // is more useful than the bare "did not work". `add_request`
                // is a V4 invite the phone has to approve, which is a refusal
                // with a next step rather than a dead end.
                let reason = answers
                    .first()
                    .map(|a| {
                        let code = a
                            .error
                            .as_deref()
                            .or(a.status.as_deref())
                            .unwrap_or("refused");
                        match &a.add_request {
                            Some(request) => format!(
                                "the group refused the change ({code}); it needs an invite approval ({})",
                                request.code
                            ),
                            None => format!("the group refused the change ({code})"),
                        }
                    })
                    .unwrap_or_else(|| "the group refused the change".to_string());
                return Err(reason);
            }
            Ok(applied)
        })
    }

    /// Fetch (and optionally reset) a group's invite link.
    pub fn get_group_invite_link(
        &self,
        group_jid: String,
        reset: bool,
    ) -> Task<Result<String, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let group: Jid = group_jid
                .parse()
                .map_err(|_| "not a group address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            live.client
                .groups()
                .get_invite_link(&group, reset)
                .await
                .map_err(|e| e.to_string())
        })
    }

    /// Group metadata behind an invite code, without joining.
    pub fn preview_group_invite(&self, invite_code: String) -> Task<Result<GroupDetails, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let meta = live
                .client
                .groups()
                .get_invite_info(&invite_code)
                .await
                .map_err(|_| "this invite link is invalid or has expired".to_string())?;
            // Invite previews can omit our participant even after a successful
            // join. Check the participating overview by group ID in that case.
            let mut is_member =
                participants_include_self(&meta.participants, &own_jids(&live.client));
            let mut count = meta.participants.len();
            if !is_member {
                is_member = match live.client.groups().list_participating().await {
                    Ok(groups) => groups.iter().any(|entry| {
                        if entry.id != meta.id {
                            return false;
                        }
                        if let Some(total) = entry.participant_count {
                            count = total as usize;
                        }
                        true
                    }),
                    Err(_) => live.resolve_chat_names.known_member(&meta.id),
                };
            }
            if let Some(name) = meta.subject.as_deref() {
                live.resolve_chat_names.remember_subject(&meta.id, name);
            }
            if is_member {
                // An invite to a group this account already belongs to is an
                // "Open", so make sure the local chat list has its row even
                // when the group was joined elsewhere and never hydrated here.
                let _ = live.chat_store.ensure_chat(&meta.id);
                if let Some(subject) = meta
                    .subject
                    .as_deref()
                    .filter(|name| !name.trim().is_empty())
                {
                    let _ = live.chat_store.set_chat_name(&meta.id, subject.to_string());
                }
                let _ = live.chat_store.flush().await;
            }
            Ok(GroupDetails {
                jid: meta.id.to_string(),
                subject: meta.subject.unwrap_or_default(),
                description: meta.description,
                owner_jid: meta.creator.map(|j| j.to_string()),
                participant_count: count,
                participants: Vec::new(),
                announce_only: meta.is_announcement,
                locked: meta.is_locked,
                is_member,
            })
        })
    }

    /// Join a group through its invite code.
    pub fn join_group(&self, invite_code: String) -> Task<Result<JoinGroupView, String>> {
        use whatsapp_rust::wacore::iq::groups::JoinGroupResult;

        let ui = self.ui_sender.clone();
        let session = self.session.clone();
        self.exec.spawn(async move {
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            match live
                .client
                .groups()
                .join_with_invite_code(&invite_code)
                .await
                .map_err(|e| e.to_string())?
            {
                JoinGroupResult::Joined(jid) => {
                    live.resolve_chat_names.group_changed(&jid, true);
                    materialize_group(
                        &live.chat_store,
                        &live.resolve_chat_names,
                        &jid,
                        wacore::time::now_millis(),
                    )
                    .await;
                    let _ = ui.send(velo_core::UiEvent::GroupMembershipChanged {
                        jid: jid.to_string(),
                        joined: true,
                    });
                    Ok(JoinGroupView {
                        jid: jid.to_string(),
                        pending_approval: false,
                    })
                }
                JoinGroupResult::PendingApproval(jid) => Ok(JoinGroupView {
                    jid: jid.to_string(),
                    pending_approval: true,
                }),
            }
        })
    }

    /// Leave a group.
    pub fn leave_group(&self, group_jid: String) -> Task<Result<(), String>> {
        let ui = self.ui_sender.clone();
        let session = self.session.clone();
        self.exec.spawn(async move {
            let group: Jid = group_jid
                .parse()
                .map_err(|_| "not a group address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            leave_confirmed(&live.client, &group).await?;
            live.resolve_chat_names.group_changed(&group, false);
            let _ = ui.send(velo_core::UiEvent::GroupMembershipChanged {
                jid: group_jid,
                joined: false,
            });
            Ok(())
        })
    }

    /// Set announce-only (admins send) and locked (admins edit info) modes.
    pub fn set_group_permissions(
        &self,
        group_jid: String,
        announce_only: bool,
        locked: bool,
    ) -> Task<Result<(), String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let group: Jid = group_jid
                .parse()
                .map_err(|_| "not a group address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let groups = live.client.groups();
            groups
                .set_announce(&group, announce_only)
                .await
                .map_err(|e| e.to_string())?;
            groups
                .set_locked(&group, locked)
                .await
                .map_err(|e| e.to_string())
        })
    }

    /// Pending membership requests for a group.
    pub fn list_group_join_requests(
        &self,
        group_jid: String,
    ) -> Task<Result<Vec<JoinRequestView>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let group: Jid = group_jid
                .parse()
                .map_err(|_| "not a group address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let requests = live
                .client
                .groups()
                .get_membership_requests(&group)
                .await
                .map_err(|e| e.to_string())?;
            Ok(requests
                .into_iter()
                .map(|r| JoinRequestView {
                    jid: r.jid.to_string(),
                    request_time_secs: r.request_time,
                })
                .collect())
        })
    }

    /// Approve or reject one pending membership request.
    pub fn manage_group_join_request(
        &self,
        group_jid: String,
        participant_jid: String,
        approve: bool,
    ) -> Task<Result<(), String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let group: Jid = group_jid
                .parse()
                .map_err(|_| "not a group address".to_string())?;
            let participant = parse_participant(&participant_jid)?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let groups = live.client.groups();
            if approve {
                groups
                    .approve_membership_requests(&group, &[participant])
                    .await
                    .map_err(|e| e.to_string())?;
            } else {
                groups
                    .reject_membership_requests(&group, &[participant])
                    .await
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        })
    }
}

/// One group in the participating set.
#[derive(Debug, Clone)]
pub struct GroupListEntry {
    pub jid: String,
    pub subject: String,
    pub participant_count: usize,
}

/// Full metadata for one group.
#[derive(Debug, Clone)]
pub struct GroupDetails {
    pub jid: String,
    pub subject: String,
    pub description: Option<String>,
    pub owner_jid: Option<String>,
    pub participant_count: usize,
    pub participants: Vec<GroupParticipantView>,
    pub announce_only: bool,
    pub locked: bool,
    /// Whether this account is already among the group's participants.
    pub is_member: bool,
}

/// One member with its role.
#[derive(Debug, Clone)]
pub struct GroupParticipantView {
    pub jid: String,
    pub is_admin: bool,
    pub is_superadmin: bool,
}

pub use velo_core::ParticipantChange;

/// One pending membership request.
#[derive(Debug, Clone)]
pub struct JoinRequestView {
    pub jid: String,
    pub request_time_secs: Option<u64>,
}

/// What joining through an invite code produced.
#[derive(Debug, Clone)]
pub struct JoinGroupView {
    pub jid: String,
    pub pending_approval: bool,
}

/// A JID or a phone number, the way a script passes people.
///
/// The phone branch accepts only phone punctuation, not any string that
/// happens to contain enough digits. Stripping to digits from arbitrary text
/// made `user5511999999999` and `contato:5511999999999` resolve to a real
/// number, and a group mutation aimed at a typo would then act on whichever
/// person that number belongs to. What is allowed is a valid JID, or a string
/// built from `+`, digits, spaces, `-`, `(` and `)` with at least eight
/// digits, which is what a phone number looks like however it is written.
fn parse_participant(raw: &str) -> Result<Jid, String> {
    if let Ok(jid) = raw.parse::<Jid>() {
        return Ok(jid);
    }
    let looks_like_a_phone_number = raw
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | ' ' | '-' | '(' | ')'));
    if looks_like_a_phone_number {
        let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
        if digits.len() >= 8 {
            return Ok(Jid::pn(&digits));
        }
    }
    Err(format!("not a JID or phone number: {raw}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_membership_tracks_only_our_own_add_and_remove() {
        use wacore::stanza::groups::{GroupNotificationAction, GroupParticipantInfo};
        let mine = vec!["123@lid".to_owned()];
        let participant = |id: &str| {
            GroupParticipantInfo::builder()
                .jid(id.parse().unwrap())
                .build()
        };
        let add = GroupNotificationAction::add()
            .participants(vec![participant("123@lid")])
            .build();
        let other = GroupNotificationAction::remove()
            .participants(vec![participant("456@lid")])
            .build();
        let leave = GroupNotificationAction::remove()
            .participants(vec![participant("123@lid")])
            .build();
        assert_eq!(own_membership_change(&add, &mine), Some(true));
        assert_eq!(own_membership_change(&other, &mine), None);
        assert_eq!(own_membership_change(&leave, &mine), Some(false));
    }

    #[test]
    fn only_admins_post_in_an_announcement_group() {
        assert_eq!(
            posting_state(true, true, false),
            (true, Some(PostingBlock::AdminsOnly))
        );
        assert_eq!(posting_state(true, true, true), (true, None));
        assert_eq!(posting_state(false, true, false), (true, None));
    }

    #[test]
    fn a_former_member_is_told_so_before_anything_about_admins() {
        assert_eq!(
            posting_state(true, false, false),
            (true, Some(PostingBlock::NotMember))
        );
        assert_eq!(
            posting_state(false, false, false),
            (true, Some(PostingBlock::NotMember))
        );
    }

    #[test]
    fn channel_admins_post_and_followers_are_blocked() {
        assert_eq!(
            channel_posting_state(Some(NewsletterRole::Owner)),
            (true, None)
        );
        assert_eq!(
            channel_posting_state(Some(NewsletterRole::Admin)),
            (true, None)
        );
        assert_eq!(
            channel_posting_state(Some(NewsletterRole::Subscriber)),
            (true, Some(PostingBlock::ChannelFollower))
        );
        assert_eq!(
            channel_posting_state(Some(NewsletterRole::Guest)),
            (true, Some(PostingBlock::ChannelFollower))
        );
        assert_eq!(
            channel_posting_state(None),
            (true, Some(PostingBlock::ChannelFollower))
        );
    }

    #[test]
    fn unconfirmed_posting_permission_stays_unknown() {
        assert_eq!(unknown_posting_state(), (false, None));
    }

    #[test]
    fn a_jid_is_read_as_itself() {
        let jid = parse_participant("559900000001@s.whatsapp.net").expect("a JID");
        assert_eq!(jid.user, "559900000001");
    }

    /// Every way a phone number is written, with the punctuation dropped.
    #[test]
    fn a_phone_number_is_read_from_its_punctuation() {
        for raw in [
            "559900000001",
            "+55 99 0000-0001",
            "(55) 990000-0001",
            "+559900000001",
        ] {
            let jid = parse_participant(raw).expect(raw);
            assert_eq!(jid.user, "559900000001", "{raw}");
        }
    }

    /// Text is not a phone number: without this, a label with enough digits
    /// in it resolved to whoever that number belongs to, and a group change
    /// aimed at a typo landed on a stranger.
    #[test]
    fn text_with_digits_in_it_is_not_a_phone_number() {
        for raw in [
            "user5511999999999",
            "contato:5511999999999",
            "5511999999999x",
            "abc12345678",
            "5511999999999@s.whatsapp.net extra",
        ] {
            assert!(parse_participant(raw).is_err(), "{raw} was accepted");
        }
    }

    /// A number too short to be one is refused rather than sent to the
    /// server, which would answer a change for nobody.
    #[test]
    fn too_few_digits_is_not_a_phone_number() {
        for raw in ["", "123", "+1 (99) 9"] {
            assert!(parse_participant(raw).is_err(), "{raw} was accepted");
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod local_roster_tests {
    use super::*;

    #[tokio::test]
    async fn cached_members_and_misses_never_run_the_bot() {
        let stores = std::sync::Arc::new(crate::StoreRegistry::new(format!(
            "file:cached-roster-{}?mode=memory&cache=shared",
            std::process::id()
        )));
        let account = stores.create_account().await.unwrap();
        let mut client =
            WhatsAppClient::new_for_account_with_registry(account, stores.clone()).unwrap();
        let _events = client.take_events().unwrap();
        let (bot, live, _) = WhatsAppClient::open_session(
            &stores,
            account,
            &client.ui_sender,
            &client.session,
            super::super::chat_names::ChatNameResolveSignal::new(),
        )
        .await
        .unwrap();
        let group = "999000@g.us";
        let member: Jid = "999000000001@s.whatsapp.net".parse().unwrap();
        let info = wacore::client::context::GroupRoutingInfo::new(
            vec![member.clone()],
            wacore::types::message::AddressingMode::Pn,
        );
        live.client
            .persistence_manager()
            .backend()
            .put_group_metadata(group, &serde_json::to_vec(&info).unwrap())
            .await
            .unwrap();
        let roster = client
            .cached_group_roster(group.into())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(roster.members.len(), 1);
        assert_eq!(roster.members[0].jid, member.to_string());
        assert!(!roster.posting_known);
        assert_eq!(roster.posting_blocked, None);
        let channel = client
            .cached_group_roster("120363000000000002@newsletter".into())
            .await
            .unwrap()
            .unwrap();
        assert!(!channel.posting_known);
        assert_eq!(channel.posting_blocked, None);
        let missing = client
            .cached_group_roster("999001@g.us".into())
            .await
            .unwrap()
            .unwrap_err();
        assert!(missing.contains("not cached locally"));
        crate::whatsapp::completion::report_shutdown(&bot.client().shutdown().await);
        client.close(std::time::Duration::from_secs(1)).await;
    }
}
