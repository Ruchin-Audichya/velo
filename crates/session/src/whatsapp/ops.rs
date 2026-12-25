//! Operations a scriptable front end asks for beyond reads and sends:
//! polls, profiles, contacts, locations, status broadcasts, channels,
//! media fetch and history coverage.
//!
//! The shapes returned here are session-owned views — plain data with no
//! wire in them. The daemon maps each onto its protocol DTOs, which is
//! what keeps this crate from depending on the transport it serves.

use std::sync::Arc;

use portable_atomic::{AtomicBool, Ordering};
use velo_chat_store::MessageCoverage;
use velo_core::{SelfHistoryStatus, UiEvent};
use whatsapp_rust::wacore::proto_helpers::MessageExt as _;
use whatsapp_rust::wacore_binary::jid::{Jid, JidExt as _};
use whatsapp_rust::waproto::whatsapp as wa;

use super::WhatsAppClient;
use super::convert::{poll_creation_of, stored_to_chat_message};
use crate::exec::Task;

/// How long a backfill waits for the phone's answer to land in the store.
///
/// The request returns as soon as it is sent; the rows arrive later, on the
/// history-sync path. Long enough for a cold phone to wake and answer, short
/// enough that an unreachable one costs a wait and not a hung command.
const HISTORY_SYNC_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// One explicit request per click. The timer survives completion and cancellation.
const SELF_HISTORY_BATCH: i64 = 50;
const SELF_HISTORY_COOLDOWN: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Default)]
pub(crate) struct SelfHistoryState {
    next_allowed: Option<wacore::time::Instant>,
    active: Option<Arc<AtomicBool>>,
    resume: Option<(Jid, String)>,
}

impl SelfHistoryState {
    fn begin(&mut self, now: wacore::time::Instant) -> Result<Arc<AtomicBool>, String> {
        if let Some(deadline) = self.next_allowed
            && now < deadline
        {
            let seconds = (deadline - now).as_nanos().div_ceil(1_000_000_000);
            return Err(format!("self-history-wait:{seconds}"));
        }
        if self.active.is_some() {
            return Err("history request already running".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.active = Some(Arc::clone(&cancel));
        self.next_allowed = Some(now + SELF_HISTORY_COOLDOWN);
        Ok(cancel)
    }

    pub(super) fn cancel(&self) {
        if let Some(cancel) = &self.active {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// Strip the device suffix before requesting history.
fn self_history_key(chat: &Jid) -> String {
    Jid::new(chat.user_base(), chat.server).to_string()
}

/// The oldest message in a newest-first page that can anchor a history
/// request. Locally minted membership notices cannot name a wire message.
fn next_self_history_anchor(
    page: &[velo_chat_store::StoredMessage],
) -> Option<&velo_chat_store::StoredMessage> {
    page.iter().rev().find(|row| row.group_membership.is_none())
}

/// Only the linked account may request a self-chat backfill without a
/// stored anchor. Keep PN and LID namespaces distinct when matching.
fn self_history_addresses(chat: &Jid, account: &[String]) -> Vec<Jid> {
    let mut addresses = Vec::new();
    for raw in account {
        let Ok(jid) = raw.parse::<Jid>() else {
            continue;
        };
        if (jid.is_pn() || jid.is_lid()) && !jid.user_base().is_empty() {
            addresses.push(Jid::new(jid.user_base(), jid.server));
        }
    }
    let bare = Jid::new(chat.user_base(), chat.server);
    if !addresses.contains(&bare) {
        addresses.clear();
    }
    addresses
}

pub(super) fn history_sync_progressed(before: MessageCoverage, after: MessageCoverage) -> bool {
    after.stored_count > before.stored_count
        || after
            .oldest_ms
            .zip(before.oldest_ms)
            .is_some_and(|(after, before)| after < before)
}

/// One poll, as its creation message describes it.
///
/// Tallies are not decrypted here: votes arrive encrypted to the creation's
/// secret and counting them is a separate pass. What listing answers is
/// what exists and what can be voted on.
#[derive(Debug, Clone)]
pub struct PollView {
    pub id: String,
    pub chat_jid: String,
    pub question: String,
    pub options: Vec<String>,
    pub selectable_count: u32,
}

/// Whether a phone number is on WhatsApp.
#[derive(Debug, Clone)]
pub struct ContactCheckView {
    pub phone: String,
    pub is_registered: bool,
    pub jid: Option<String>,
}

/// One address-book row, labels included.
#[derive(Debug, Clone)]
pub struct ContactView {
    pub jid: String,
    pub name: Option<String>,
    pub push_name: Option<String>,
    pub phone: Option<String>,
    pub is_business: bool,
    pub alias: Option<String>,
    pub tags: Vec<String>,
}

/// An address-book row as the plain view the daemon maps onto its DTO.
fn contact_view_of(entry: velo_chat_store::ContactEntry) -> ContactView {
    let jid = entry.jid.to_string();
    let phone = jid.split('@').next().map(str::to_string);
    let is_business = entry.business_name.is_some();
    ContactView {
        jid,
        name: entry.full_name.or(entry.first_name).or(entry.business_name),
        push_name: entry.push_name,
        phone,
        is_business,
        alias: entry.alias,
        tags: entry.tags,
    }
}

/// One subscribed channel.
#[derive(Debug, Clone)]
pub struct ChannelView {
    pub jid: String,
    pub muted: Option<bool>,
    pub name: String,
    pub description: Option<String>,
    pub subscriber_count: u64,
    pub picture_url: Option<String>,
    /// Whether the server says this account already follows the channel.
    pub is_subscribed: bool,
}

/// How much history the store holds.
#[derive(Debug, Clone, Copy)]
pub struct HistoryCoverage {
    pub stored_count: u64,
    pub oldest_ms: Option<i64>,
    pub newest_ms: Option<i64>,
}

/// One backfilled media file, with the hash the daemon keys its cache by.
#[derive(Debug, Clone)]
pub struct BackfillFile {
    pub message_id: String,
    pub chat_jid: String,
    pub content_hash: Vec<u8>,
    pub bytes: Vec<u8>,
}

/// What a media backfill attempted and fetched.
#[derive(Debug, Clone)]
pub struct BackfillReport {
    pub requested: u64,
    pub files: Vec<BackfillFile>,
}

impl WhatsAppClient {
    /// Interrupt the library's current reconnect wait. Pause/resume wakes the
    /// running supervisor; it does not construct another bot or open a store.
    pub fn retry_connection(&self) -> Task<Result<(), String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let client = &live.client;
            if !client.auto_reconnect_enabled() {
                return Err("the WhatsApp session has ended".to_string());
            }
            // A click that arrived just after recovery must not drop a healthy
            // connection, or the calls running over it.
            if client.is_socket_connected() {
                return Ok(());
            }
            client.pause().await;
            client.resume();
            Ok(())
        })
    }

    /// Create a poll. Returns the server-assigned message id and timestamp.
    pub fn create_poll(
        &self,
        to: String,
        question: String,
        options: Vec<String>,
        selectable_count: u32,
    ) -> Task<Result<(String, i64), String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat: Jid = to.parse().map_err(|_| "not a chat address".to_string())?;
            if question.is_empty() {
                return Err("poll question must not be empty".to_string());
            }
            if options.len() < 2 {
                return Err("a poll needs at least two options".to_string());
            }
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let created = live
                .client
                .polls()
                .create(&chat, &question, &options, selectable_count.max(1))
                .await
                .map_err(|e| e.to_string())?;
            let result = created.send_result();
            Ok((
                result.message_id.to_string(),
                whatsapp_rust::wacore::time::now_millis(),
            ))
        })
    }

    /// Vote on a poll by option index.
    ///
    /// The names, the secret and the creator behind those indexes come from
    /// the stored creation message: a vote encrypts the option hashes to
    /// the creation's secret, and none of the three is guessable. The
    /// secret is read off the stored proto first, falling back to the
    /// library's own secret index for rows compacted before votes existed
    /// — those had the envelope stripped and history never overwrites them,
    /// so without the fallback they stay unvotable forever.
    pub fn vote_poll(
        &self,
        chat_jid: String,
        poll_id: String,
        selected_option_indices: Vec<u32>,
    ) -> Task<Result<(), String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat: Jid = chat_jid
                .parse()
                .map_err(|_| "not a chat address".to_string())?;
            if selected_option_indices.is_empty() {
                return Err("no options selected".to_string());
            }
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let stored = live
                .chat_store
                .message(&chat, &poll_id)
                .await
                .map_err(|e| format!("database query failed: {e}"))?
                .ok_or_else(|| "poll message not found".to_string())?;
            let proto = stored
                .message
                .as_deref()
                .ok_or_else(|| "that message has no poll content".to_string())?;
            let base = proto.get_base_message();
            let creation =
                poll_creation_of(base).ok_or_else(|| "that message is not a poll".to_string())?;
            let mut names = Vec::with_capacity(selected_option_indices.len());
            for index in &selected_option_indices {
                let option = creation
                    .options
                    .get(*index as usize)
                    .and_then(|o| o.option_name.clone())
                    .ok_or_else(|| format!("poll has no option {index}"))?;
                names.push(option);
            }
            // Outgoing direct history rows can have an empty sender. The
            // poll's creator is us, not the default JID hydrated from that
            // empty column; encryption and the vote key both need our real
            // identity in the chat's addressing namespace.
            let creator = if stored.from_me && !chat.is_group() {
                if chat.is_lid() {
                    live.client.lid().or_else(|| live.client.pn())
                } else {
                    live.client.pn()
                }
                .ok_or_else(|| "account JID unavailable for poll vote".to_string())?
            } else {
                stored.sender_jid.clone()
            };
            let secret = base
                .message_context_info
                .as_option()
                .and_then(|info| info.message_secret.clone());
            let secret = match secret {
                Some(secret) => secret,
                None => live
                    .chat_store
                    .poll_secret(&chat, &creator, &poll_id)
                    .await
                    .map_err(|e| format!("database query failed: {e}"))?
                    .ok_or_else(|| "the poll's secret was not stored".to_string())?,
            };
            let result = live
                .client
                .polls()
                .vote_raw(&chat, &poll_id, &creator, &secret, &names)
                .await
                .map_err(|e| e.to_string())?;
            if let Err(error) = live
                .chat_store
                .record_operation(&chat, result.message_id.as_str())
            {
                log::warn!(
                    "poll vote was sent but its acknowledgement could not be tracked: {error}"
                );
            }
            Ok(())
        })
    }

    /// Polls as their creation messages describe them, newest first.
    pub fn list_polls(
        &self,
        chat_jid: Option<String>,
        limit: i64,
    ) -> Task<Result<Vec<PollView>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat = chat_jid
                .map(|j| {
                    j.parse::<Jid>()
                        .map_err(|_| "not a chat address".to_string())
                })
                .transpose()?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let limit = limit.clamp(1, 100) as usize;
            let mut polls = Vec::with_capacity(limit);
            let mut before = None;
            while polls.len() < limit {
                let rows = live
                    .chat_store
                    .poll_messages_page(chat.as_ref(), before, limit as i64)
                    .await
                    .map_err(|e| format!("database query failed: {e}"))?;
                if rows.is_empty() {
                    break;
                }
                let page_is_short = rows.len() < limit;
                before = rows.last().map(velo_chat_store::MessageCursor::from);
                polls.extend(
                    rows.into_iter()
                        .filter_map(poll_view_of)
                        .take(limit - polls.len()),
                );
                if page_is_short {
                    break;
                }
            }
            Ok(polls)
        })
    }

    /// One poll by its message id.
    pub fn get_poll(
        &self,
        chat_jid: String,
        poll_id: String,
    ) -> Task<Result<Option<PollView>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat: Jid = chat_jid
                .parse()
                .map_err(|_| "not a chat address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let stored = live
                .chat_store
                .message(&chat, &poll_id)
                .await
                .map_err(|e| format!("database query failed: {e}"))?;
            Ok(stored.and_then(poll_view_of))
        })
    }

    /// Send a location pin.
    pub fn send_location(
        &self,
        to: String,
        latitude: f64,
        longitude: f64,
        name: Option<String>,
    ) -> Task<Result<(String, i64), String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat: Jid = to.parse().map_err(|_| "not a chat address".to_string())?;
            if !latitude.is_finite() || !longitude.is_finite() {
                return Err("invalid coordinates".to_string());
            }
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let message = {
                let mut constructed: wa::Message = Default::default();
                constructed.location_message = whatsapp_rust::buffa::MessageField::some({
                    let mut constructed: wa::message::LocationMessage = Default::default();
                    constructed.degrees_latitude = Some(latitude);
                    constructed.degrees_longitude = Some(longitude);
                    constructed.name = name;
                    constructed
                });
                constructed
            };
            let client = &live.client;
            let msg_id = client.generate_message_id();
            super::record_outgoing(
                &live.chat_store,
                &chat,
                msg_id.as_str(),
                &message,
                &live.resolve_chat_names,
            )?;
            let options = whatsapp_rust::SendOptions::default().with_message_id(msg_id.clone());
            match client
                .send(whatsapp_rust::SendRequest::new(&chat, message).with_options(options))
                .await
            {
                Ok(_) => Ok((
                    msg_id.into_string(),
                    whatsapp_rust::wacore::time::now_millis(),
                )),
                Err(e) => {
                    super::mark_send_failed(&live.chat_store, &chat, msg_id.as_str());
                    Err(e.to_string())
                }
            }
        })
    }

    /// Publish a text status broadcast.
    pub fn send_status(&self, text: String) -> Task<Result<(String, i64), String>> {
        use whatsapp_rust::features::{StatusPrivacySetting, StatusSendOptions};

        let session = self.session.clone();
        self.exec.spawn(async move {
            if text.is_empty() {
                return Err("status text must not be empty".to_string());
            }
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let result = live
                .client
                .status()
                .send_text(
                    &text,
                    0xFF1E_6E4F,
                    wa::message::extended_text_message::FontType::System,
                    &[],
                    StatusSendOptions::default().with_privacy(StatusPrivacySetting::Contacts),
                )
                .await
                .map_err(|e| e.to_string())?;
            if let Err(error) = live
                .chat_store
                .record_operation(&Jid::status_broadcast(), result.message_id.as_str())
            {
                log::warn!("status was sent but its acknowledgement could not be tracked: {error}");
            }
            Ok((
                result.message_id.to_string(),
                whatsapp_rust::wacore::time::now_millis(),
            ))
        })
    }

    /// Set the "recado" (about) text.
    pub fn set_profile_about(&self, about: String) -> Task<Result<(), String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            live.client
                .profile()
                .set_status_text(&about)
                .await
                .map_err(|e| e.to_string())
        })
    }

    /// Set the push display name.
    pub fn set_profile_name(&self, name: String) -> Task<Result<(), String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            if name.is_empty() {
                return Err("profile name must not be empty".to_string());
            }
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            live.client
                .profile()
                .set_push_name(&name)
                .await
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
    }

    /// Set the profile picture from a daemon-local image file.
    pub fn set_profile_picture_from_path(&self, file_path: String) -> Task<Result<(), String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let path = std::path::PathBuf::from(&file_path);
            let data = crate::exec::unblock(move || std::fs::read(&path))
                .await
                .map_err(|e| format!("the update could not start: {e}"))?
                .map_err(|e| format!("could not read {file_path}: {e}"))?;
            if data.is_empty() {
                return Err(format!("{file_path} is empty"));
            }
            live.client
                .profile()
                .set_profile_picture(data)
                .await
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
    }

    /// Remove the profile picture.
    pub fn remove_profile_picture(&self) -> Task<Result<(), String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            live.client
                .profile()
                .remove_profile_picture()
                .await
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
    }

    /// Check live whether a phone number is registered on WhatsApp.
    pub fn check_contact(&self, phone: String) -> Task<Result<ContactCheckView, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let digits: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.len() < 8 {
                return Err(format!("not a phone number: {phone}"));
            }
            let jid = Jid::pn(&digits);
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let answers = live
                .client
                .contacts()
                .is_on_whatsapp(std::slice::from_ref(&jid))
                .await
                .map_err(|e| e.to_string())?;
            let first = answers.into_iter().next();
            Ok(ContactCheckView {
                phone: digits,
                is_registered: first.as_ref().is_some_and(|r| r.is_registered),
                jid: first.map(|r| r.jid.to_string()),
            })
        })
    }

    /// Set (or clear, with `None`) a contact's device-local alias,
    /// returning the updated row.
    pub fn set_contact_alias(
        &self,
        jid: String,
        alias: Option<String>,
    ) -> Task<Result<Option<ContactView>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let target: Jid = jid.parse().map_err(|_| "not a user address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            live.chat_store
                .set_contact_alias(&target, alias)
                .await
                .map_err(|e| format!("database query failed: {e}"))?;
            live.chat_store
                .contact(&target)
                .await
                .map(|entry| entry.map(contact_view_of))
                .map_err(|e| format!("database query failed: {e}"))
        })
    }

    /// Add a device-local tag to a contact, returning the updated row.
    pub fn tag_contact(
        &self,
        jid: String,
        tag: String,
    ) -> Task<Result<Option<ContactView>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let target: Jid = jid.parse().map_err(|_| "not a user address".to_string())?;
            if tag.is_empty() {
                return Err("tag must not be empty".to_string());
            }
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            live.chat_store
                .tag_contact(&target, tag)
                .await
                .map_err(|e| format!("database query failed: {e}"))?;
            live.chat_store
                .contact(&target)
                .await
                .map(|entry| entry.map(contact_view_of))
                .map_err(|e| format!("database query failed: {e}"))
        })
    }

    /// Remove a device-local tag from a contact, returning the updated row.
    pub fn untag_contact(
        &self,
        jid: String,
        tag: String,
    ) -> Task<Result<Option<ContactView>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let target: Jid = jid.parse().map_err(|_| "not a user address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            live.chat_store
                .untag_contact(&target, &tag)
                .await
                .map_err(|e| format!("database query failed: {e}"))?;
            live.chat_store
                .contact(&target)
                .await
                .map(|entry| entry.map(contact_view_of))
                .map_err(|e| format!("database query failed: {e}"))
        })
    }

    /// Contacts matching a query, labels included.
    pub fn list_contact_views(
        &self,
        query: Option<String>,
        limit: i64,
    ) -> Task<Result<Vec<ContactView>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let entries = live
                .chat_store
                .contacts(query, limit.clamp(1, 200))
                .await
                .map_err(|e| format!("loading contacts failed: {e}"))?;
            Ok(entries.into_iter().map(contact_view_of).collect())
        })
    }

    /// Refresh contacts from the network, then read back the refreshed rows:
    /// the one asked about, or the first page of the book.
    pub fn refresh_contacts_and_read(
        &self,
        jid: Option<String>,
    ) -> Task<Result<Vec<ContactView>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            Self::refresh_into(&session, jid.clone()).await?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            match jid {
                Some(j) => {
                    let target: Jid = j.parse().map_err(|_| "not a user address".to_string())?;
                    let entry = live
                        .chat_store
                        .contact(&target)
                        .await
                        .map_err(|e| format!("database query failed: {e}"))?;
                    Ok(entry.into_iter().map(contact_view_of).collect())
                }
                None => {
                    let entries = live
                        .chat_store
                        .contacts(None, 200)
                        .await
                        .map_err(|e| format!("loading contacts failed: {e}"))?;
                    Ok(entries.into_iter().map(contact_view_of).collect())
                }
            }
        })
    }

    /// The network half of a contact refresh, shared by the counter and the
    /// read-back.
    async fn refresh_into(
        session: &super::SessionSlot,
        jid: Option<String>,
    ) -> Result<usize, String> {
        let targets: Vec<Jid> = match jid {
            Some(j) => vec![j.parse().map_err(|_| "not a user address".to_string())?],
            None => {
                let Some(live) = session.lock().await.clone() else {
                    return Err("no session yet".to_string());
                };
                live.chat_store
                    .contacts(None, 10_000)
                    .await
                    .map_err(|e| format!("database query failed: {e}"))?
                    .into_iter()
                    .map(|c| c.jid)
                    .collect()
            }
        };
        let Some(live) = session.lock().await.clone() else {
            return Err("no session yet".to_string());
        };
        let mut refreshed = 0;
        for chunk in targets.chunks(50) {
            let info = live
                .client
                .contacts()
                .get_user_info(chunk)
                .await
                .map_err(|e| e.to_string())?;
            refreshed += info.len();
        }
        Ok(refreshed)
    }

    /// One contact row by JID.
    pub fn get_contact(&self, jid: String) -> Task<Result<Option<ContactView>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let target: Jid = jid.parse().map_err(|_| "not a user address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            live.chat_store
                .contact(&target)
                .await
                .map(|entry| entry.map(contact_view_of))
                .map_err(|e| format!("database query failed: {e}"))
        })
    }

    /// Refresh what the network knows about contacts: user info for every
    /// stored contact, in bounded batches, or just one when asked.
    ///
    /// Returns how many contacts answered. The library persists the LID
    /// mappings behind it, so the address book converges as a side effect.
    pub fn refresh_contacts(&self, jid: Option<String>) -> Task<Result<usize, String>> {
        let session = self.session.clone();
        self.exec
            .spawn(async move { Self::refresh_into(&session, jid).await })
    }

    /// Subscribed channels.
    pub fn list_channels(&self) -> Task<Result<Vec<ChannelView>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let mute_snapshot = live
                .chat_store
                .channel_mute_snapshot()
                .await
                .map_err(|e| e.to_string())?;
            let subscribed = live
                .client
                .newsletter()
                .list_subscribed()
                .await
                .map_err(|e| e.to_string())?;
            for meta in &subscribed {
                if !meta.name.trim().is_empty() {
                    let _ = live.chat_store.set_chat_name(&meta.jid, meta.name.clone());
                }
            }
            live.chat_store
                .apply_channel_mute_metadata(
                    subscribed
                        .iter()
                        .filter_map(|meta| meta.muted.map(|muted| (meta.jid.to_string(), muted)))
                        .collect(),
                    mute_snapshot,
                )
                .map_err(|e| e.to_string())?;
            live.chat_store.flush().await.map_err(|e| e.to_string())?;
            Ok(subscribed
                .into_iter()
                .map(|meta| {
                    let mut view = channel_view_of(meta);
                    view.is_subscribed = true;
                    view
                })
                .collect())
        })
    }

    /// One channel by JID.
    pub fn get_channel(&self, channel_jid: String) -> Task<Result<ChannelView, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let channel: Jid = channel_jid
                .parse()
                .map_err(|_| "not a channel address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let mute_snapshot = live
                .chat_store
                .channel_mute_snapshot()
                .await
                .map_err(|e| e.to_string())?;
            let meta = live
                .client
                .newsletter()
                .get_metadata(&channel)
                .await
                .map_err(|e| e.to_string())?;
            let subscribed = channel_is_subscribed(meta.role.as_ref());
            materialize_channel(&live, &channel, &meta, mute_snapshot, subscribed).await?;
            Ok(channel_view_of(meta))
        })
    }

    /// Channel metadata behind an invite code, without following it.
    ///
    /// A channel this account does not follow is read-only: no mute state and
    /// no chat row. When the viewer already follows it, the same metadata is
    /// used to materialize the local row, name and recent history, so the
    /// prompt can say "Open" and land on messages instead of an empty chat.
    pub fn preview_channel_invite(&self, invite_code: String) -> Task<Result<ChannelView, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let mute_snapshot = live
                .chat_store
                .channel_mute_snapshot()
                .await
                .map_err(|e| e.to_string())?;
            let mut meta = tokio::time::timeout(
                std::time::Duration::from_secs(15),
                live.client
                    .newsletter()
                    .get_metadata_by_invite(&invite_code),
            )
            .await
            .map_err(|_| "channel invite preview timed out".to_string())?
            .map_err(|e| format!("invite preview failed: {e}"))?;
            // The INVITE query can answer as a guest even when this account
            // follows the channel. Ask by JID for the viewer's real role before
            // saying "Follow channel", and treat a confirmed follow as the
            // authoritative metadata (it also carries the name and mute state).
            if !channel_is_subscribed(meta.role.as_ref()) {
                let by_jid = tokio::time::timeout(
                    std::time::Duration::from_secs(15),
                    live.client.newsletter().get_metadata(&meta.jid),
                )
                .await;
                if let Ok(Ok(followed)) = by_jid
                    && channel_is_subscribed(followed.role.as_ref())
                {
                    meta = followed;
                }
            }
            if channel_is_subscribed(meta.role.as_ref())
                && let Err(e) =
                    materialize_channel(&live, &meta.jid, &meta, mute_snapshot, true).await
            {
                log::warn!("could not materialize followed channel {}: {e}", meta.jid);
            }
            Ok(channel_view_of(meta))
        })
    }

    /// Follow a channel.
    pub fn join_channel(&self, channel_jid: String) -> Task<Result<ChannelView, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let channel: Jid = channel_jid
                .parse()
                .map_err(|_| "not a channel address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let mute_snapshot = live
                .chat_store
                .channel_mute_snapshot()
                .await
                .map_err(|e| e.to_string())?;
            let meta = match live.client.newsletter().join(&channel).await {
                Ok(meta) => meta,
                Err(join_error) => {
                    // Already following is not a failure for opening the
                    // channel: ask the server what the viewer's role is and
                    // continue only when it confirms the subscription.
                    let metadata = live
                        .client
                        .newsletter()
                        .get_metadata(&channel)
                        .await
                        .map_err(|_| join_error.to_string())?;
                    if !channel_is_subscribed(metadata.role.as_ref()) {
                        return Err(join_error.to_string());
                    }
                    metadata
                }
            };
            materialize_channel(&live, &channel, &meta, mute_snapshot, true).await?;
            Ok(channel_view_of(meta))
        })
    }

    /// Unfollow a channel.
    pub fn leave_channel(&self, channel_jid: String) -> Task<Result<(), String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let channel: Jid = channel_jid
                .parse()
                .map_err(|_| "not a channel address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            live.client
                .newsletter()
                .leave(&channel)
                .await
                .map_err(|e| e.to_string())
        })
    }

    /// Download one message's media bytes.
    pub fn download_media_by_id(
        &self,
        chat_jid: String,
        message_id: String,
    ) -> Task<Result<Vec<u8>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat: Jid = chat_jid
                .parse()
                .map_err(|_| "not a chat address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let stored = live
                .chat_store
                .message(&chat, &message_id)
                .await
                .map_err(|e| format!("database query failed: {e}"))?
                .ok_or_else(|| "message not found".to_string())?;
            let downloadable = stored_to_chat_message(stored)
                .media
                .and_then(|media| media.downloadable)
                .ok_or_else(|| "that message carries no downloadable media".to_string())?;
            live.client
                .download(
                    &downloadable,
                    whatsapp_rust::download::DownloadLimits::default(),
                )
                .await
                .map_err(|e| e.to_string())
        })
    }

    /// Ask the phone to re-upload expired media, returning the fresh path.
    pub fn retry_media(
        &self,
        chat_jid: String,
        message_id: String,
    ) -> Task<Result<String, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat: Jid = chat_jid
                .parse()
                .map_err(|_| "not a chat address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let stored = live
                .chat_store
                .message(&chat, &message_id)
                .await
                .map_err(|e| format!("database query failed: {e}"))?
                .ok_or_else(|| "message not found".to_string())?;
            let from_me = stored.from_me;
            let sender = stored.sender_jid.clone();
            let downloadable = stored_to_chat_message(stored)
                .media
                .and_then(|media| media.downloadable)
                .ok_or_else(|| "that message carries no downloadable media".to_string())?;
            let participant = (!from_me && super::participant_keyed_chat(&chat)).then_some(sender);
            let request = whatsapp_rust::features::MediaReuploadRequest {
                target: whatsapp_rust::MessageRef::new(
                    &chat,
                    whatsapp_rust::MessageId::new(&message_id).map_err(|e| e.to_string())?,
                    participant.as_ref(),
                    from_me,
                )
                .map_err(|e| e.to_string())?,
                media_key: downloadable
                    .media_key
                    .as_slice()
                    .try_into()
                    .map_err(|_| "media key must contain 32 bytes".to_string())?,
            };
            live.client
                .media_reupload()
                .request(&request)
                .await
                .map(|answer| format!("{answer:?}"))
                .map_err(|e| e.to_string())
        })
    }

    /// Starred messages, newest first, hydrated like search hits.
    ///
    /// Each message rides with its chat: starred spans conversations, and
    /// the row is where the reader jumps to.
    pub fn list_starred(
        &self,
        limit: i64,
    ) -> Task<Result<Vec<(String, velo_core::ChatMessage)>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let rows = live
                .chat_store
                .starred_messages(limit.clamp(1, 200))
                .await
                .map_err(|e| format!("database query failed: {e}"))?;
            let chats: Vec<String> = rows.iter().map(|s| s.chat_jid.to_string()).collect();
            let mut messages: Vec<velo_core::ChatMessage> =
                rows.into_iter().map(stored_to_chat_message).collect();
            Self::hydrate_sender_names(
                &live.chat_store,
                &live.client,
                &mut messages,
                &live.names,
                false,
            )
            .await;
            Ok(chats.into_iter().zip(messages).collect())
        })
    }

    /// How much history the store holds, per chat or account-wide.
    pub fn history_coverage(
        &self,
        chat_jid: Option<String>,
    ) -> Task<Result<HistoryCoverage, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat = chat_jid
                .map(|j| {
                    j.parse::<Jid>()
                        .map_err(|_| "not a chat address".to_string())
                })
                .transpose()?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let coverage = live
                .chat_store
                .message_coverage(chat.as_ref())
                .await
                .map_err(|e| format!("database query failed: {e}"))?;
            Ok(HistoryCoverage {
                stored_count: coverage.stored_count,
                oldest_ms: coverage.oldest_ms,
                newest_ms: coverage.newest_ms,
            })
        })
    }

    /// Backfill history: warm the chat page and report the coverage.
    ///
    /// Asks the primary phone first, through PDO, for whatever came before the
    /// oldest message the store can use as an anchor, excluding locally minted
    /// membership notices — the library's `fetch_message_history`,
    /// which is the on-demand sync WA Web itself uses. What arrives lands on
    /// the normal history-sync path, so the local re-read that follows drains
    /// it. A phone that refuses the request is not fatal: the local backfill is
    /// still worth having, and what it warms is what already exists here.
    pub fn history_backfill(
        &self,
        chat_jid: String,
        count: i64,
    ) -> Task<Result<HistoryCoverage, String>> {
        let session = self.session.clone();
        let reload = self.reload.clone();
        self.exec.spawn(async move {
            let mut chat: Jid = chat_jid
                .parse()
                .map_err(|_| "not a chat address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let account = super::history::own_jids(&live.client);
            let addresses = self_history_addresses(&chat, &account);
            let is_self = !addresses.is_empty();
            if is_self {
                chat = Jid::new(chat.user_base(), chat.server);
            }
            let mut oldest = live
                .chat_store
                .oldest_message(&chat)
                .await
                .map_err(|e| format!("database query failed: {e}"))?;
            // Before contact sync the account's other address can hold the
            // oldest row, even when the selected address has no rows at all.
            for address in &addresses {
                if address == &chat {
                    continue;
                }
                let Some(row) = live
                    .chat_store
                    .oldest_message(address)
                    .await
                    .map_err(|e| format!("database query failed: {e}"))?
                else {
                    continue;
                };
                let at = row.timestamp;
                if oldest.as_ref().is_none_or(|old| at < old.timestamp) {
                    oldest = Some(row);
                }
            }
            // A user explicitly requested history for an empty self-chat.
            // As for empty channels, ask for the latest batch before now.
            // A phone can decline this request without sending a reply.
            let anchor = match oldest {
                Some(row) => {
                    if addresses.contains(&row.chat_jid) {
                        chat = row.chat_jid;
                    }
                    Some((row.id, row.from_me, row.timestamp.timestamp_millis()))
                }
                None if is_self => {
                    let now = wacore::time::now_utc().timestamp_millis();
                    Some((String::new(), true, now))
                }
                None => None,
            };
            if let Some((id, from_me, timestamp_ms)) = anchor {
                // Read before the request, not after it. The baseline is what
                // the store held *before* the ask, and a reply fast enough to
                // land before a post-request read would already be inside the
                // count, so the wait would never see it grow and would spend
                // the whole budget on an answer it had.
                // Coverage includes membership notices; compare it with the
                // same population, not with the filtered request anchor.
                let before = live
                    .chat_store
                    .message_coverage(Some(&chat))
                    .await
                    .map_err(|e| format!("database query failed: {e}"))?;
                let request = live.client.fetch_message_history(
                    &chat,
                    &id,
                    from_me,
                    timestamp_ms,
                    count.clamp(1, 500) as i32,
                );
                let sent = if is_self {
                    tokio::time::timeout(HISTORY_SYNC_WAIT, request)
                        .await
                        .map_err(|_| "phone history request timed out".to_string())?
                } else {
                    request.await
                };
                if let Err(e) = sent {
                    if is_self {
                        return Err(format!("phone history request failed: {e}"));
                    }
                    // Nothing was asked, so nothing is coming: waiting for a
                    // history sync would spend the whole budget on an answer
                    // that will never arrive. The local backfill below still
                    // runs.
                    log::warn!("the phone was not asked for older history: {e}");
                } else {
                    // The phone answers asynchronously: the messages arrive as
                    // a history-sync notification the store materializes, not
                    // as the return of the request above. Reading coverage
                    // straight away would report what was here before the ask.
                    // Bounded, so a phone that never answers costs a wait and
                    // not a hang.
                    //
                    // Two ways the wait ends early, because either alone can
                    // miss an answer. An older row means the sync extended the
                    // stored time span. A higher count means rows arrived without
                    // moving it, which is what an out-of-order or
                    // same-timestamp batch does, and waiting the whole budget
                    // for a second signal that already arrived would spend
                    // fifteen seconds on a reply the store had taken.
                    let deadline = wacore::time::Instant::now() + HISTORY_SYNC_WAIT;
                    loop {
                        match live.chat_store.message_coverage(Some(&chat)).await {
                            Ok(coverage) => {
                                if history_sync_progressed(before, coverage) {
                                    break;
                                }
                            }
                            Err(e) => {
                                log::warn!("could not read the chat while waiting on history: {e}");
                                break;
                            }
                        }
                        if wacore::time::Instant::now() >= deadline {
                            break;
                        }
                        crate::exec::sleep(std::time::Duration::from_millis(200)).await;
                    }
                }
            }
            if is_self {
                reload.notify_one();
            }
            let warmed = Self::message_page(
                &live.chat_store,
                &live.client,
                &live.names,
                chat.to_string(),
                None,
                count.clamp(1, 500),
            )
            .await
            .map_err(|e| e.to_string())?;
            drop(warmed);
            let coverage = live
                .chat_store
                .message_coverage(Some(&chat))
                .await
                .map_err(|e| format!("database query failed: {e}"))?;
            Ok(HistoryCoverage {
                stored_count: coverage.stored_count,
                oldest_ms: coverage.oldest_ms,
                newest_ms: coverage.newest_ms,
            })
        })
    }

    /// Accept one manual request and do the network work off the UI thread.
    pub fn start_self_history(&self, chat_jid: String) -> Result<(), String> {
        let parsed = chat_jid.parse::<Jid>().map_err(|_| "invalid chat")?;
        let chat_jid = self_history_key(&parsed);
        let cancel = self
            .self_history
            .lock()
            .map_err(|_| "history state unavailable")?
            .begin(wacore::time::Instant::now())?;
        let session = self.session.clone();
        let reload = self.reload.clone();
        let ui_sender = self.ui_sender.clone();
        let runs = self.self_history.clone();
        drop(self.exec.spawn(async move {
            let _ = ui_sender.send(UiEvent::SelfHistoryProgress {
                jid: chat_jid.clone(),
                recovered: 0,
                status: SelfHistoryStatus::Running,
            });
            let outcome = Self::recover_self_history(&session, &runs, &parsed, &cancel).await;
            let (recovered, status) = match outcome {
                Ok(result) => result,
                Err(reason) => {
                    log::warn!("self-chat history recovery failed: {reason}");
                    (0, SelfHistoryStatus::Failed)
                }
            };
            if let Ok(mut state) = runs.lock() {
                state.active = None;
            }
            if recovered > 0 {
                reload.notify_one();
            }
            let _ = ui_sender.send(UiEvent::SelfHistoryProgress {
                jid: chat_jid,
                recovered,
                status,
            });
        }));
        Ok(())
    }

    /// Stop waiting for the reply. A request already sent cannot be recalled.
    pub fn cancel_self_history(&self, _chat_jid: &str) {
        if let Ok(state) = self.self_history.lock() {
            state.cancel();
        }
    }

    async fn recover_self_history(
        session: &super::SessionSlot,
        runs: &super::SelfHistoryRuns,
        requested: &Jid,
        cancel: &AtomicBool,
    ) -> Result<(u64, SelfHistoryStatus), String> {
        let Some(live) = session.lock().await.clone() else {
            return Err("no session yet".to_string());
        };
        let account = super::history::own_jids(&live.client);
        let addresses = self_history_addresses(requested, &account);
        if addresses.is_empty() {
            return Err("history recovery is only available for your own chat".to_string());
        }
        let mut chat = Jid::new(requested.user_base(), requested.server);
        let store = &live.chat_store;
        let resume = runs.lock().ok().and_then(|state| state.resume.clone());
        let mut anchor = None;
        if let Some((key, id)) = resume
            && addresses.contains(&key)
        {
            anchor = store.message(&key, &id).await.map_err(|e| e.to_string())?;
        }
        // Start at the newest message so an isolated old document cannot
        // hide a gap. Later clicks continue from the previous page.
        if anchor.is_none() {
            let (page, _) = store
                .page_for_account(&chat, account.clone(), None, SELF_HISTORY_BATCH)
                .await
                .map_err(|e| e.to_string())?;
            anchor = page.into_iter().find(|row| row.group_membership.is_none());
        }
        if let Some(row) = &anchor
            && addresses.contains(&row.chat_jid)
        {
            chat = row.chat_jid.clone();
        }
        let cursor = anchor.as_ref().map(velo_chat_store::MessageCursor::from);
        let (before, _) = store
            .page_for_account(&chat, account.clone(), cursor.clone(), SELF_HISTORY_BATCH)
            .await
            .map_err(|e| e.to_string())?;
        let known = before
            .into_iter()
            .map(|row| row.id)
            .collect::<std::collections::HashSet<_>>();
        let coverage = store
            .message_coverage(Some(&chat))
            .await
            .map_err(|e| e.to_string())?;
        let (id, from_me, at) = match &anchor {
            Some(row) => {
                let timestamp = row.timestamp.timestamp_millis();
                (row.id.as_str(), row.from_me, timestamp)
            }
            None => ("", true, wacore::time::now_utc().timestamp_millis()),
        };
        if cancel.load(Ordering::Relaxed) {
            return Ok((0, SelfHistoryStatus::Cancelled));
        }
        let client = &live.client;
        let count = SELF_HISTORY_BATCH as i32;
        let request = client.fetch_message_history(&chat, id, from_me, at, count);
        crate::exec::with_timeout(request, HISTORY_SYNC_WAIT)
            .await
            .ok_or_else(|| "phone history request timed out".to_string())?
            .map_err(|e| e.to_string())?;

        // Only local reads below. Never request a second batch automatically.
        let deadline = wacore::time::Instant::now() + HISTORY_SYNC_WAIT;
        let mut last_count = coverage.stored_count;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Ok((0, SelfHistoryStatus::Cancelled));
            }
            let current = store
                .message_coverage(Some(&chat))
                .await
                .map_err(|e| e.to_string())?;
            let timed_out = wacore::time::Instant::now() >= deadline;
            if !timed_out && current.stored_count == last_count {
                crate::exec::sleep(std::time::Duration::from_millis(500)).await;
                continue;
            }
            last_count = current.stored_count;
            let (mut older, _) = store
                .page_for_account(&chat, account.clone(), cursor.clone(), SELF_HISTORY_BATCH)
                .await
                .map_err(|e| e.to_string())?;
            let full = older.len() == SELF_HISTORY_BATCH as usize;
            if !full {
                // An isolated, previously saved PDF can predate the entire
                // returned batch. Do not skip the gap on the next click.
                older.retain(|row| !known.contains(&row.id));
            }
            let recovered = older
                .iter()
                .filter(|row| !known.contains(&row.id) && row.timestamp.timestamp_millis() <= at)
                .count() as u64;
            if recovered > 0 || timed_out {
                if (full || recovered > 0)
                    && let Ok(mut state) = runs.lock()
                {
                    state.resume = next_self_history_anchor(&older)
                        .map(|row| (row.chat_jid.clone(), row.id.clone()));
                }
                return Ok((recovered, SelfHistoryStatus::Done));
            }
            crate::exec::sleep(std::time::Duration::from_millis(500)).await;
        }
    }

    /// Drop the stored payload of revoked messages, keeping tombstones.
    pub fn purge_messages(&self, chat_jid: Option<String>) -> Task<Result<u64, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat = chat_jid
                .map(|j| {
                    j.parse::<Jid>()
                        .map_err(|_| "not a chat address".to_string())
                })
                .transpose()?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            live.chat_store
                .purge_revoked_payload(chat.as_ref())
                .await
                .map_err(|e| format!("database query failed: {e}"))
        })
    }

    /// Delete empty chat rows. Returns how many were removed.
    pub fn cleanup_chats(&self) -> Task<Result<u64, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            live.chat_store
                .cleanup_empty_chats()
                .await
                .map_err(|e| format!("database query failed: {e}"))
        })
    }

    /// Bulk-fetch media for the backfill candidates: every message carrying
    /// media, with its bytes and the hash the daemon keys its cache by.
    ///
    /// Failures are per-message, not fatal: a backfill repairs what it can
    /// and reports the rest by omission, which is what the daemon counts
    /// against the candidates. The fetch is bounded by the limit, like
    /// every other listing here.
    pub fn backfill_media(
        &self,
        chat_jid: Option<String>,
        limit: i64,
    ) -> Task<Result<BackfillReport, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat = chat_jid
                .map(|j| {
                    j.parse::<Jid>()
                        .map_err(|_| "not a chat address".to_string())
                })
                .transpose()?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let rows = live
                .chat_store
                .pending_media_messages(chat.as_ref(), limit.clamp(1, 200))
                .await
                .map_err(|e| format!("database query failed: {e}"))?;
            let mut report = BackfillReport {
                requested: 0,
                files: Vec::new(),
            };
            for stored in rows {
                let chat_jid = stored.chat_jid.to_string();
                let message_id = stored.id.clone();
                let Some(downloadable) = stored_to_chat_message(stored)
                    .media
                    .and_then(|media| media.downloadable)
                else {
                    continue;
                };
                report.requested += 1;
                match live
                    .client
                    .download(
                        &downloadable,
                        whatsapp_rust::download::DownloadLimits::default(),
                    )
                    .await
                {
                    Ok(bytes) => report.files.push(BackfillFile {
                        message_id,
                        chat_jid,
                        content_hash: downloadable.content_hash().to_vec(),
                        bytes,
                    }),
                    Err(e) => {
                        log::warn!("a backfill download failed: {e}");
                    }
                }
            }
            Ok(report)
        })
    }

    /// Messages carrying media, naming a media backfill's candidates.
    ///
    /// Each message rides with its chat, like starred: the backfill
    /// downloads by (chat, id).
    pub fn pending_media(
        &self,
        chat_jid: Option<String>,
        limit: i64,
    ) -> Task<Result<Vec<(String, velo_core::ChatMessage)>, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat = chat_jid
                .map(|j| {
                    j.parse::<Jid>()
                        .map_err(|_| "not a chat address".to_string())
                })
                .transpose()?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let rows = live
                .chat_store
                .pending_media_messages(chat.as_ref(), limit.clamp(1, 200))
                .await
                .map_err(|e| format!("database query failed: {e}"))?;
            let chats: Vec<String> = rows.iter().map(|s| s.chat_jid.to_string()).collect();
            let messages: Vec<velo_core::ChatMessage> =
                rows.into_iter().map(stored_to_chat_message).collect();
            Ok(chats.into_iter().zip(messages).collect())
        })
    }
}

/// A stored row as the poll its creation message describes.
fn poll_view_of(stored: velo_chat_store::StoredMessage) -> Option<PollView> {
    let proto = stored.message.as_deref()?;
    let creation = poll_creation_of(proto.get_base_message())?;
    Some(PollView {
        id: stored.id,
        chat_jid: stored.chat_jid.to_string(),
        question: creation.name.clone().unwrap_or_default(),
        options: creation
            .options
            .iter()
            .map(|o| o.option_name.clone().unwrap_or_default())
            .collect(),
        selectable_count: creation.selectable_options_count.unwrap_or(1),
    })
}

/// Whether a channel metadata role means this account follows the channel.
/// Guest access is not a follow.
pub(super) fn channel_is_subscribed(
    role: Option<&whatsapp_rust::features::NewsletterRole>,
) -> bool {
    matches!(
        role,
        Some(
            whatsapp_rust::features::NewsletterRole::Owner
                | whatsapp_rust::features::NewsletterRole::Admin
                | whatsapp_rust::features::NewsletterRole::Subscriber
        )
    )
}

/// A channel as a plain view.
fn channel_view_of(meta: whatsapp_rust::features::NewsletterMetadata) -> ChannelView {
    let is_subscribed = channel_is_subscribed(meta.role.as_ref());
    ChannelView {
        muted: meta.muted,
        jid: meta.jid.to_string(),
        name: meta.name,
        description: meta.description,
        subscriber_count: meta.subscriber_count,
        picture_url: meta.picture_url,
        is_subscribed,
    }
}

/// How long a channel history request may wait on the server. The library's
/// IQ timeout is 75 seconds, long enough for one silent channel to hold the
/// whole channel sync pass behind it.
const CHANNEL_HISTORY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// Ask the phone for recent posts of an empty channel through the on-demand
/// history sync path. An empty local channel has no real anchor, so the
/// request asks for posts before now with an empty ID. A successful send only
/// queues the request; any reply arrives asynchronously through the normal
/// history-sync handler.
async fn request_channel_backfill(client: &std::sync::Arc<whatsapp_rust::Client>, channel: &Jid) {
    let now = wacore::time::now_utc().timestamp_millis();
    let request = client.fetch_message_history(channel, "", false, now, 50);
    match tokio::time::timeout(CHANNEL_HISTORY_TIMEOUT, request).await {
        Ok(Ok(_)) => log::debug!("requested channel history from phone for {channel}"),
        Ok(Err(e)) => log::warn!("phone history request failed for {channel}: {e}"),
        Err(_) => log::warn!("phone history request timed out for {channel}"),
    }
}

/// Fetch the latest page of a channel's messages and commit it. Best-effort:
/// a failure leaves the row and name already stored.
pub(super) async fn fetch_channel_history(
    client: &std::sync::Arc<whatsapp_rust::Client>,
    chat_store: &velo_chat_store::ChatStore,
    channel: &Jid,
) {
    let newsletter = client.newsletter();
    let fetched = tokio::time::timeout(
        CHANNEL_HISTORY_TIMEOUT,
        newsletter.get_messages(channel, 50, None),
    )
    .await;
    let messages = match fetched {
        Ok(Ok(messages)) => messages,
        Ok(Err(e)) => {
            log::warn!("channel history fetch failed for {channel}: {e}");
            return;
        }
        Err(_) => {
            log::warn!("channel history fetch timed out for {channel}");
            return;
        }
    };
    if messages.is_empty() {
        if let Ok(coverage) = chat_store.message_coverage(Some(channel)).await
            && coverage.stored_count == 0
        {
            request_channel_backfill(client, channel).await;
        }
        return;
    }
    let returned = messages.len();
    let mut batch = Vec::with_capacity(returned);
    let mut undecodable: Vec<String> = Vec::new();
    for msg in messages {
        let Some(body) = msg.message else {
            if undecodable.len() < 5 {
                undecodable.push(format!(
                    "server={} type={:?} media={} sender={}",
                    msg.server_id,
                    msg.message_type_raw,
                    msg.media_type.is_some(),
                    msg.is_sender
                ));
            }
            continue;
        };
        let id = msg
            .message_id
            .map(|m| m.to_string())
            .unwrap_or_else(|| msg.server_id.to_string())
            .into();
        let timestamp = chrono::DateTime::from_timestamp(msg.timestamp as i64, 0)
            .unwrap_or_else(wacore::time::now_utc);
        let source = wacore::types::message::MessageSource {
            chat: channel.clone(),
            sender: channel.clone(),
            is_from_me: msg.is_sender,
            ..Default::default()
        };
        let info = wacore::types::message::MessageInfo {
            source,
            id,
            newsletter_server_id: Some(msg.server_id),
            timestamp,
            ..Default::default()
        };
        batch.push(
            wacore::types::events::InboundMessage::builder()
                .message(std::sync::Arc::new(body))
                .info(std::sync::Arc::new(info))
                .build(),
        );
    }
    let built = batch.len();
    if built < returned {
        log::warn!("channel history for {channel}: decoded {built}/{returned}: {undecodable:?}");
    }
    if built == 0 {
        return;
    }
    if let Err(e) = chat_store.commit_inbound_batch(&batch).await {
        log::warn!("channel history commit failed for {channel} ({built} messages): {e}");
    } else if let Err(e) = chat_store.flush().await {
        log::warn!("channel history flush failed for {channel}: {e}");
    }
}

/// Persist the row, name and mute state of a channel from authoritative
/// metadata. The mute snapshot must have been taken before the metadata
/// request so a stale answer cannot overwrite a newer local change.
async fn materialize_channel(
    live: &super::Session,
    channel: &Jid,
    meta: &whatsapp_rust::features::NewsletterMetadata,
    mute_snapshot: velo_chat_store::ChannelMuteSnapshot,
    subscribed: bool,
) -> Result<(), String> {
    if subscribed {
        live.chat_store.restore_channel(channel)
    } else {
        live.chat_store.ensure_chat(channel)
    }
    .map_err(|e| e.to_string())?;
    // The join response can omit the channel's name even though the JID query
    // carries it. Without this fallback the row is created nameless and the
    // header renders the generic "Channel" until some later pass renames it.
    let mut name = meta.name.trim().to_owned();
    if name.is_empty() {
        match live.client.newsletter().get_metadata(&meta.jid).await {
            Ok(fresh) if !fresh.name.trim().is_empty() => {
                name = fresh.name.trim().to_owned();
            }
            Ok(_) => {}
            Err(e) => {
                log::debug!("could not fetch channel name for {}: {e}", meta.jid);
            }
        }
    }
    if !name.is_empty() {
        let _ = live.chat_store.set_chat_name(channel, name);
    }
    if let Some(muted) = meta.muted {
        live.chat_store
            .apply_channel_mute_metadata(vec![(meta.jid.to_string(), muted)], mute_snapshot)
            .map_err(|e| e.to_string())?;
    }
    live.chat_store.flush().await.map_err(|e| e.to_string())?;
    fetch_channel_history(&live.client, &live.chat_store, channel).await;
    Ok(())
}

#[cfg(test)]
mod self_history_tests {
    use super::*;

    #[test]
    fn one_click_reserves_one_minute_even_after_cancellation() {
        let mut state = SelfHistoryState::default();
        let now = wacore::time::Instant::now();
        let flag = state.begin(now).unwrap();
        assert_eq!(SELF_HISTORY_BATCH, 50);
        assert_eq!(state.begin(now).unwrap_err(), "self-history-wait:60");
        state.cancel();
        assert!(flag.load(Ordering::Relaxed));
        state.active = None;
        let almost = now + std::time::Duration::from_millis(59_999);
        assert_eq!(state.begin(almost).unwrap_err(), "self-history-wait:1");
        let ready = now + std::time::Duration::from_secs(60);
        assert!(state.begin(ready).is_ok());
        assert!(state.begin(ready).is_err());
    }

    #[test]
    fn only_this_accounts_two_addresses_allow_empty_history_requests() {
        let account = vec![
            "15550100199:57@s.whatsapp.net".to_string(),
            "123456789:57@lid".to_string(),
        ];
        let phone = Jid::pn("15550100199");
        let lid = Jid::lid("123456789");
        let expected = vec![phone.clone(), lid.clone()];
        assert_eq!(self_history_addresses(&phone, &account), expected);
        assert_eq!(self_history_addresses(&lid, &account), expected);
        let wrong_phone = Jid::pn("123456789");
        let wrong_lid = Jid::lid("15550100199");
        assert!(self_history_addresses(&wrong_phone, &account).is_empty());
        assert!(self_history_addresses(&wrong_lid, &account).is_empty());
        assert!(self_history_addresses(&phone, &[]).is_empty());
    }

    #[test]
    fn self_history_map_key_ignores_device_suffixes() {
        let phone: Jid = "15550100199:57@s.whatsapp.net".parse().unwrap();
        let lid: Jid = "123456789:57@lid".parse().unwrap();
        assert_eq!(self_history_key(&phone), "15550100199@s.whatsapp.net");
        assert_eq!(self_history_key(&lid), "123456789@lid");
    }

    fn stored_row(
        id: &str,
        ms: i64,
        seq: i64,
        membership: Option<velo_core::GroupMembership>,
    ) -> velo_chat_store::StoredMessage {
        let jid: Jid = "15550100199@s.whatsapp.net".parse().unwrap();
        velo_chat_store::StoredMessage {
            group_membership: membership,
            chat_jid: jid.clone(),
            id: id.to_string(),
            sender_jid: jid,
            from_me: true,
            timestamp: whatsapp_rust::wacore::time::from_millis(ms).unwrap(),
            kind: velo_chat_store::MessageKind::Text,
            text: Some("note".into()),
            message: None,
            status: velo_chat_store::MessageStatus::Delivered,
            starred: false,
            edited_at: None,
            revoked: false,
            local_revoke_placeholder: false,
            received_as_shared_history: false,
            seq,
        }
    }

    #[test]
    fn next_anchor_is_the_oldest_message_that_can_name_a_wire_row() {
        let notice = velo_core::GroupMembership {
            action: velo_core::MembershipAction::Add,
            actor: None,
            participants: vec![],
        };
        let page = vec![
            stored_row("newest", 3_000, 3, None),
            stored_row("middle", 2_000, 2, None),
            stored_row("notice", 1_000, 1, Some(notice)),
        ];
        let next = next_self_history_anchor(&page).expect("an older usable row");
        assert_eq!(next.id, "middle");

        let only_notices = vec![stored_row(
            "notice",
            1_000,
            1,
            Some(velo_core::GroupMembership {
                action: velo_core::MembershipAction::Add,
                actor: None,
                participants: vec![],
            }),
        )];
        assert!(next_self_history_anchor(&only_notices).is_none());
        assert!(next_self_history_anchor(&[]).is_none());
    }
}
