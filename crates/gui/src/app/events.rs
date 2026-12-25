//! Translation of `UiEvent`s from the session into view state.
//!
//! Kept apart from the rest of the app because it is the one place allowed to
//! mutate state in response to the outside world; everything else reacts to a
//! user action.

use super::*;

impl WhatsAppApp {
    /// Handle a single UI event
    pub(super) fn handle_event(&mut self, event: UiEvent, cx: &mut Context<Self>) {
        if matches!(
            self.app_state,
            AppState::LoggedOut { .. } | AppState::OfflineLoggedOut { .. }
        ) && matches!(
            event,
            UiEvent::InitComplete
                | UiEvent::Connected
                | UiEvent::PairSuccess
                | UiEvent::QrCode { .. }
                | UiEvent::PairCode { .. }
                | UiEvent::Disconnected(_)
                | UiEvent::IncomingCall(_)
                | UiEvent::OutgoingCallStarted { .. }
                | UiEvent::CallAccepted(_)
                | UiEvent::CallAnswered { .. }
        ) {
            return;
        }
        match event {
            UiEvent::InitComplete => {
                self.app_state = AppState::Connecting;
                // From here on there is a `theme.json` to watch, whether or
                // not this session ever reaches the pairing screen.
                self.ensure_heartbeat(cx);
                cx.notify();
            }
            UiEvent::GroupMembershipChanged { jid, joined } => {
                if let Some(prompt) = self.invite_prompt.as_mut()
                    && prompt.jid.as_deref() == Some(jid.as_str())
                {
                    prompt.already_joined = joined;
                }
                let selected = self.selected_chat.as_deref() == Some(jid.as_str());
                if self.rosters_in_flight.contains(&jid) {
                    self.stale_rosters.insert(jid.clone());
                }
                if joined {
                    self.departed_chats.remove(&jid);
                    self.ensure_chat(&jid);
                    // A group can have no message to supply a sidebar sort
                    // key. Give it a slot while the committed row loads.
                    if let Some(chat) = self.find_chat_mut(&jid)
                        && chat.last_message_time.is_none()
                    {
                        chat.last_message_time = Some(wacore::time::now_utc());
                        self.chats
                            .sort_by(|a, b| super::chats::chat_list_order(a, b));
                        self.invalidate_chat_cache();
                    }
                    self.demand_avatars_for(std::slice::from_ref(&jid));
                    self.group_rosters.remove(&jid);
                    if selected {
                        self.request_group_members(&jid);
                    }
                } else {
                    self.group_rosters.insert(
                        jid.clone(),
                        velo_core::GroupRoster {
                            jid,
                            members: Vec::new(),
                            posting_known: true,
                            posting_blocked: Some(velo_core::PostingBlock::NotMember),
                            details: None,
                        },
                    );
                    if selected {
                        self.group_panel = None;
                        self.contact_info_open = false;
                    }
                }
                cx.notify();
            }
            UiEvent::ChannelRemoved { jid } | UiEvent::GroupChatRemoved { jid } => {
                // An explicit deletion also retires the open conversation.
                // Normal history pagination still defers visible chats.
                if self.visible_chat.as_deref() == Some(jid.as_str()) {
                    self.visible_chat = None;
                }
                self.departed_chats.insert(jid);
                self.prune_departed_chats(cx);
                cx.notify();
            }
            UiEvent::HistoryLoaded {
                mut chats,
                complete,
                next,
            } => {
                // A scoped refresh can describe just the address used for
                // the send. Its acknowledgement doesn't prove that older
                // messages at the other address were deleted.
                if !complete {
                    for chat in &mut chats {
                        if chat.history_complete
                            && let Some(sent) = chat.messages.last()
                            && sent.is_from_me
                            && self.is_own_number(&chat.jid)
                            && let Some(current) = self.find_chat(&chat.jid)
                            && current.messages.iter().any(|m| m.id == sent.id)
                        {
                            chat.history_complete = false;
                        }
                    }
                }
                // Debug, not info: a store invalidation reloads history, and
                // acks and receipts make several of those per message.
                debug!(
                    "Loaded {} chats from durable history (complete: {complete})",
                    chats.len()
                );
                // Prune only against a COMPLETE load: there absence means the
                // chat was archived/deleted (possibly on another device), so
                // it must leave the UI too. A truncated load can't distinguish
                // that from a chat that merely fell past the window, so it
                // never prunes. The selected chat is spared either way so the
                // open conversation isn't yanked mid-view. Live-only chats
                // (`!from_store`) are spared too: during initial pairing the
                // store is still empty while live messages already populate
                // the UI, and an early reload (e.g. a push-name commit) sends
                // a complete-but-empty load that must not wipe them — whereas
                // a store-originated chat missing from a complete load really
                // was deleted/archived. (Skipping empty loads instead would
                // break clearing the last chat deleted on another device.)
                // Whatever else this load says, it says the store answered:
                // a list that ended before a history sync did has more behind
                // it now. Not gated on `complete`, which an account of a
                // hundred chats never is — see `reopen_finished_pages`.
                let reloaded: Vec<String> = chats.iter().map(|c| c.jid.clone()).collect();
                self.reopen_finished_pages(&reloaded, cx);
                // And this load says where the list stands, which is the one
                // answer that beats anything inferred from it: `next` is the
                // position it stopped at, and a complete load is the whole
                // list. Applied after the reopen above, so the load's own
                // answer is the one that survives.
                self.note_chat_list_end(complete, next, cx);
                if complete {
                    let loaded: std::collections::HashSet<&str> =
                        chats.iter().map(|c| c.jid.as_str()).collect();
                    // What the last frame drew, not what is selected: see
                    // `survives_complete_load`.
                    let visible = self.visible_chat.clone();
                    // Rebuilt from this load rather than added to: a chat that
                    // comes back — unarchived elsewhere — is in `loaded` again
                    // and is no longer owed a removal.
                    let mut departed = std::collections::HashSet::new();
                    let mut dropped: Vec<String> = Vec::new();
                    let mut cache = self.message_list_cache.borrow_mut();
                    self.chats.retain(|c| {
                        match survives_complete_load(c, &loaded, visible.as_deref()) {
                            Survival::Keep => true,
                            // Gone from the store, but on screen. Spared
                            // now and remembered, so that looking away
                            // finishes the removal instead of it lingering
                            // until some later reload happens to say so
                            // again.
                            Survival::Defer => {
                                departed.insert(c.jid.clone());
                                true
                            }
                            // The cache is keyed by JID alone, so a dropped
                            // chat whose JID is later recreated with the same
                            // message count and layout inputs would render the
                            // removed chat's messages. Message data must not
                            // cross a chat lifetime.
                            Survival::Drop => {
                                cache.remove(&c.jid);
                                dropped.push(c.jid.clone());
                                false
                            }
                        }
                    });
                    drop(cache);
                    // And where its history continued: a position that
                    // outlives its chat is one a recreated chat inherits, and
                    // a conversation that believes it has everything asks for
                    // nothing. See `forget_chat_paging`.
                    self.forget_chat_paging(&dropped, cx);
                    // An archived scan may have deferred a deleted row that
                    // is still on screen. This active-only complete load says
                    // nothing about archived rows, so keep that debt until
                    // the conversation stops being visible.
                    departed.extend(
                        self.departed_chats
                            .iter()
                            .filter(|jid| {
                                self.chats
                                    .iter()
                                    .any(|chat| chat.jid.as_str() == jid.as_str() && chat.archived)
                            })
                            .cloned(),
                    );
                    self.departed_chats = departed;
                }
                // The updates this load itself brought back already read:
                // the store has caught up on those, and only those. Read off
                // the load rather than the merge, because a merge keeps the
                // row this window marked and it is indistinguishable
                // afterwards from one the store agreed about.
                let agreed: std::collections::HashSet<String> = chats
                    .iter()
                    .filter(|chat| chat.is_status)
                    .flat_map(|chat| chat.messages.iter())
                    .filter(|message| message.is_read)
                    .map(|message| message.id.clone())
                    .collect();
                self.install_chats(chats, &agreed, cx);
                cx.notify();
            }
            // Only the daemon's guarded readiness path can remove bytes.
            // Metadata can arrive after newer readiness through the publisher.
            UiEvent::AvatarsResolved { resolutions } => {
                for resolution in resolutions {
                    if let velo_core::AvatarOutcome::Found { picture_id, .. } = resolution.outcome
                        && let Some(chat) = self.find_chat_mut(&resolution.jid)
                    {
                        chat.resolve_avatar(Some(picture_id));
                    }
                }
            }
            UiEvent::AvatarReady { jid, key } => {
                self.avatar_manager.on_avatar_ready(&jid, &key);
                if let Some(chat) = self.find_chat_mut(&jid) {
                    // An empty key is WhatsApp saying this chat has no
                    // picture: the placeholder is the right drawing, and any
                    // cached bytes have to stop being pointed at.
                    chat.ready_avatar(key);
                    self.invalidate_chat_cache();
                    cx.notify();
                }
            }
            UiEvent::AvatarFailed { jid, retryable } => {
                let until = self.avatar_manager.on_avatar_failed(&jid, retryable);
                self.last_avatar_window_fingerprint = None;
                if retryable {
                    let duration = until.saturating_duration_since(wacore::time::Instant::now());
                    let entity = cx.entity().downgrade();
                    cx.spawn(async move |_, cx| {
                        crate::platform::sleep(duration).await;
                        let _ = entity.update(cx, |app, cx| {
                            app.avatar_manager.bump_demand_epoch();
                            app.last_avatar_window_fingerprint = None;
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            UiEvent::QrCode { code, timeout_secs } => {
                // The phone code keeps the deadline it was issued with. A
                // QR rotates every few seconds and a phone code lives for
                // minutes; one shared clock made each refresh of one restate
                // the other's remaining life as its own.
                let pair_code = match &self.app_state {
                    AppState::WaitingForPairing { pair_code, .. } => pair_code.clone(),
                    _ => None,
                };
                // The one that could not be drawn keeps the one before it.
                // A rotation arrives every few seconds and the previous code
                // is still scannable for a moment; replacing it with nothing
                // left "Waiting for a code…" on screen under a life bar
                // counting down over nothing at all.
                let previous = match &self.app_state {
                    AppState::WaitingForPairing { qr_code, .. } => qr_code.clone(),
                    _ => None,
                };
                let cached_qr = generate_qr_png(&code)
                    .map(|png_bytes| CachedQrCode {
                        data: code,
                        png_bytes: Arc::new(png_bytes),
                    })
                    .map(|qr| Issued::new(qr, timeout_secs, wacore::time::now_utc()))
                    .or(previous);
                self.app_state = AppState::WaitingForPairing {
                    qr_code: cached_qr,
                    pair_code,
                };
                // The countdown on that screen is read off the clock during
                // render, and nothing else repaints while it is up.
                self.ensure_heartbeat(cx);
                cx.notify();
            }
            UiEvent::PairCode { code, timeout_secs } => {
                let qr_code = match &self.app_state {
                    AppState::WaitingForPairing { qr_code, .. } => qr_code.clone(),
                    _ => None,
                };
                self.app_state = AppState::WaitingForPairing {
                    qr_code,
                    pair_code: Some(Issued::new(code, timeout_secs, wacore::time::now_utc())),
                };
                self.ensure_heartbeat(cx);
                cx.notify();
            }
            UiEvent::PairSuccess => {
                self.app_state = AppState::Syncing;
                cx.notify();
            }
            UiEvent::Connected => {
                self.recovery.update(cx, |recovering, _| recovering.stop());
                self.app_state = AppState::Connected;
                if let Some(client) = self.client.as_ref() {
                    client.set_online(self.window_focused);
                }
                // A roster ask that failed while the connection was down is
                // not retried on its own. The conversation on screen is the
                // one worth asking about again now that sending works.
                if let Some(jid) = self.selected_chat.clone() {
                    self.request_group_members(&jid);
                }
                cx.notify();
            }
            UiEvent::LoggedOut(message) => {
                self.uploads = Default::default();
                self.self_history = None;
                if matches!(&self.app_state, AppState::OfflineLoggedOut { .. }) {
                    return;
                }
                self.recovery.update(cx, |recovering, _| recovering.stop());
                self.leave_connected_view(None, cx);
                self.invalidate_document_downloads();
                crate::components::emoji_grid::clear_session();
                self.app_state = AppState::LoggedOut { message };
                cx.notify();
            }
            UiEvent::Disconnected(reason) => {
                // WhatsApp disconnected, but the daemon connection carrying
                // this event is still alive. Its supervisor owns recovery.
                warn!("WhatsApp disconnected: {reason}");
                self.self_history = None;
                self.leave_connected_view(None, cx);
                self.recovery.update(cx, |recovering, _| recovering.stop());
                self.app_state = AppState::Offline;
                let mut calls = self.calls.read(cx).state().clone();
                calls.end_all();
                self.adopt_calls(calls, cx);
                cx.notify();
            }
            UiEvent::Error(msg) | UiEvent::SessionResyncRequired(msg) => {
                self.connection_ended(velo_core::Fault::unreachable(msg), cx);
            }
            UiEvent::MessageReceived {
                chat_jid,
                message,
                sender_name,
                chat_name,
                notification_allowed,
                notification_title,
                notification_archived,
                chat_muted_until_ms,
            } => {
                let auto_target = crate::labs::current()
                    .auto_download
                    .any_media()
                    .then(|| (chat_jid.clone(), message.id.clone()));
                self.handle_message_received(
                    chat_jid,
                    *message,
                    sender_name,
                    IncomingMessageMetadata::new(
                        notification_allowed,
                        notification_title,
                        notification_archived,
                        chat_name,
                    )
                    .with_mute(chat_muted_until_ms),
                    cx,
                );
                if let Some((auto_chat, auto_id)) = auto_target {
                    self.maybe_auto_download_message(auto_chat, auto_id, false, cx);
                }
                // A live status update brings its own 24-hour deadline with
                // it, and it can be the earliest one on screen.
                self.ensure_status_tick(cx);
                cx.notify();
            }
            UiEvent::UploadChanged { local_id, phase } => self.upload_changed(&local_id, phase, cx),
            UiEvent::MessageIdAssigned {
                chat_jid,
                local_id,
                message_id,
            } => {
                self.uploads.assigned(&chat_jid, &local_id, &message_id);
                self.arrivals.assigned(&chat_jid, &local_id, &message_id);
                if let Some(sent) = self
                    .sent_mentions
                    .iter_mut()
                    .find(|(id, ..)| *id == local_id)
                {
                    sent.0.clone_from(&message_id);
                }
                let chat_jid = self.self_chat_key(chat_jid);
                if let Some(chat) = self.find_chat_mut(&chat_jid) {
                    // Re-insert, not mutate in place: messages sort by
                    // (timestamp, id) and the rename can reorder same-second
                    // siblings.
                    chat.rename_message(&local_id, &message_id);
                    // A rename, not an acknowledgement: this id is invented
                    // locally *before* the send is even awaited, so ticking
                    // it as Sent here would promise delivery for a message
                    // still queued — or about to fail. The tick comes from
                    // the store's own ServerAck, through the reload.
                }
                self.invalidate_message_cache(&chat_jid, cx);
                self.invalidate_chat_cache();
                cx.notify();
            }
            UiEvent::SendFailed {
                chat_jid,
                message_id,
                reason,
            } => {
                self.upload_failed(&chat_jid, &message_id, cx);
                let chat_jid = self.self_chat_key(chat_jid);
                warn!(
                    "Send failed for {} in {}: {}",
                    message_id,
                    observe_str(&chat_jid),
                    reason
                );
                if let Some(chat) = self.find_chat_mut(&chat_jid)
                    && chat.mark_send_failed(&message_id)
                {
                    self.invalidate_message_cache(&chat_jid, cx);
                    self.invalidate_chat_cache();
                    cx.notify();
                }
                self.notify_user(reason, notices::Tone::Problem, cx);
            }
            UiEvent::ChatPresence {
                chat_jid,
                sender_jid,
                sender_name,
                composing,
            } => {
                self.handle_chat_presence(chat_jid, sender_jid, sender_name, composing, cx);
            }
            UiEvent::AccountUpdated { name, jid, lid } => {
                if (self.account_jid != jid || self.account_lid != lid)
                    && let Some(window) = self.modal_window
                {
                    let _ = window.update(cx, |_, window, cx| {
                        super::clear_window_message_selection(window, cx);
                    });
                }
                if self.account_name != name || self.account_jid != jid || self.account_lid != lid {
                    self.account_name = name;
                    self.account_jid = jid;
                    self.account_lid = lid;
                    self.reconcile_self_chat(cx);
                    // The rows say "(You)" off this, so they are stale now.
                    self.invalidate_chat_cache();
                    cx.notify();
                }
            }
            UiEvent::SystemNotice {
                chat_jid,
                notice_id,
                at,
                notice,
            } => {
                self.handle_system_notice(chat_jid, notice_id, at, notice, cx);
            }
            UiEvent::PresenceUpdated { jid, availability } => {
                // Only the foreground header consumes contact availability.
                // Ignore broadcasts, groups, self and updates for an old chat.
                if self.is_connected()
                    && self.window_focused
                    && self.visible_chat.as_deref() == Some(&jid)
                    && self.selected_chat.as_deref() == Some(&jid)
                    && jid
                        .parse::<Jid>()
                        .is_ok_and(|peer| peer.is_pn() || peer.is_lid())
                    && !self.is_own_number(&jid)
                    && self.presence.set_availability(jid, availability)
                {
                    if self.presence.needs_expiry() {
                        self.ensure_tick(cx);
                    }
                    cx.notify();
                }
            }
            UiEvent::ReceiptReceived {
                chat_jid,
                message_ids,
                receipt_type,
            } => {
                self.refresh_message_info_for(&message_ids, cx);
                self.handle_receipt_received(chat_jid, message_ids, receipt_type, cx);
                cx.notify();
            }
            UiEvent::ReactionReceived {
                chat_jid,
                message_id,
                sender,
                emoji,
            } => {
                self.handle_reaction_received(chat_jid, message_id, sender, emoji, cx);
                cx.notify();
            }
            // A call is state, and the daemon is the only thing that writes
            // it. Every transition below was already folded into the shared
            // `CallState` and published as `CallsChanged`, which arrives on
            // the state channel *before* this event — so applying it a second
            // time here is not a redundancy, it is a different answer. It read
            // its own work as a fresh offer and parked the live call's id in
            // `waiting`, drawing a strip for a caller who did not exist whose
            // Decline hung up on the one who did. These arms observe; only
            // `adopt_calls` writes.
            UiEvent::IncomingCall(call) => {
                info!(
                    "Incoming {} call from {}",
                    if call.is_video { "video" } else { "audio" },
                    observe_str(&call.caller_jid)
                );
            }
            UiEvent::CallAccepted(call_id) => {
                info!("Call {call_id} accepted by peer");
            }
            // What the call is drawn as comes from the state the daemon
            // publishes beside this; the event is what says so out loud.
            UiEvent::CallAnswered { call_id, is_video } => {
                info!(
                    "Call {call_id} answered as {}",
                    if is_video { "video" } else { "voice" }
                );
            }
            // Said out loud *and* drawn: the call ends immediately behind
            // this, so without a notice the person sees a call that appeared
            // and vanished. The reason is the library's own words, which is
            // the point — "the relay refused the answer" is something to act
            // on, and a call that silently disappears is not.
            UiEvent::CallMediaFailed { call_id, reason } => {
                warn!("Call {call_id} could not bring up media: {reason}");
                self.notify_user(
                    crate::tr!(call_failed, reason),
                    crate::app::notices::Tone::Problem,
                    cx,
                );
            }
            // Said out loud rather than only logged: the call carries on
            // without video — answered or placed as voice, or left without
            // the upgrade — so without a notice the person gets a voice
            // call with no account of where the picture went. Unlike the
            // failure above, nothing ends behind this.
            UiEvent::CallVideoUnavailable { call_id, reason } => {
                warn!("Call {call_id} is continuing without video: {reason}");
                self.notify_user(
                    crate::tr!(camera_failed, reason),
                    crate::app::notices::Tone::Problem,
                    cx,
                );
            }
            UiEvent::CallEnded(call_id) => {
                info!("Call {call_id} ended");
            }
            UiEvent::CallEndedElsewhere(call_id) => {
                info!("Call {call_id} was handled on another device");
            }
            // Nothing to draw and nothing to write down: the removal that
            // carries this also carries `Ending::Nothing`, which is what the
            // conversation reads. Logged so a refused accept is not silent to
            // whoever is reading the console.
            UiEvent::CallUnrecorded(call_id) => {
                info!("Call {call_id} left no record: it was never answered here");
            }
            // The correction, not the request: the state it names is what the
            // session found on the handle after an announcement that did not
            // go out as asked. What the window draws comes from the daemon's
            // call state, which has already been given the same value.
            UiEvent::CallMuteChanged { call_id, muted } => {
                info!(
                    "Call {call_id} microphone is {}",
                    if muted { "muted" } else { "open" }
                );
                // The answer to what this window asked for, and the last word
                // on it: what the state frames carried in the meantime was
                // the mute the daemon still held.
                self.settle_call_muted(&call_id, muted, cx);
            }
            // What the camera really is, once the daemon has opened or closed
            // it — and, unlike the mute correction, the *answer* to what this
            // window asked for. The state published beside it is what a pane
            // is drawn from, but a settle that agrees with the state changes
            // nothing and so travels alone: a camera that would not open is
            // announced off against a state that was already off, no frame
            // goes out, and a button left waiting on one stays lit for the
            // rest of the call. So the answer is taken from here.
            UiEvent::CallVideoChanged {
                call_id,
                stream,
                on,
            } => {
                info!(
                    "Call {call_id}: the {stream:?} camera is {}",
                    if on { "on" } else { "off" }
                );
                self.settle_call_video(&call_id, stream, on, cx);
            }
            // A question, and the answer is this side's camera coming on —
            // or the question being withdrawn, which is just as much news:
            // a request the peer cancelled is one no camera can still answer.
            UiEvent::CallVideoRequested { call_id, pending } => {
                info!(
                    "Call {call_id}: the peer {} video",
                    if pending {
                        "asked to add"
                    } else {
                        "is no longer asking for"
                    }
                );
                // Nothing to apply: what the window draws comes from the call
                // state the daemon publishes beside this, the same way mute
                // does. The event is what says it out loud.
            }
            UiEvent::OutgoingCallStarted {
                call_id,
                recipient_jid,
                placeholder_id: _,
                // The kind the offer went out as is state, and the daemon
                // folds it into the stage it renames; this side draws it from
                // there like everything else about the call.
                is_video: _,
            } => {
                info!(
                    "Outgoing call started: {} to {}",
                    call_id,
                    observe_str(&recipient_jid)
                );
                // The one thing that is not state: a *command*. The id we
                // cancelled with was the placeholder we invented, which the
                // session never knew, so a call the user gave up on while it
                // was still connecting is ringing at the far end with nothing
                // holding it. The daemon not tracking it is what says so.
                if !self.call_state(cx).holds(&call_id)
                    && let Some(client) = &self.client
                {
                    info!("cancelling {call_id}, which nobody is waiting for");
                    client.cancel_call(&call_id);
                }
            }
            UiEvent::OutgoingCallFailed {
                recipient_jid,
                error,
            } => {
                warn!(
                    "Outgoing call to {} failed: {}",
                    observe_str(&recipient_jid),
                    error
                );
            }
            UiEvent::SelfHistoryProgress {
                jid,
                recovered,
                status,
            } => self.handle_self_history_progress(jid, recovered, status, cx),
        }
    }

    fn handle_self_history_progress(
        &mut self,
        jid: String,
        recovered: u64,
        status: SelfHistoryStatus,
        cx: &mut Context<Self>,
    ) {
        if !self.is_own_number(&jid) {
            return;
        }
        let target = self.self_chat_key(jid);
        match status {
            SelfHistoryStatus::Running => {
                self.self_history = Some(SelfHistoryState {
                    jid: target.clone(),
                    recovered,
                    status,
                });
                self.forget_chat_paging(std::slice::from_ref(&target), cx);
                self.ensure_timeline_page(&target, cx);
                cx.notify();
            }
            SelfHistoryStatus::Done => {
                self.self_history = None;
                self.forget_chat_paging(std::slice::from_ref(&target), cx);
                self.ensure_timeline_page(&target, cx);
                let text = if recovered == 0 {
                    crate::tr!(SelfHistoryNone).to_string()
                } else {
                    crate::tr!(self_history_progress, recovered)
                };
                self.notify_user(text, notices::Tone::Info, cx);
                cx.notify();
            }
            SelfHistoryStatus::Cancelled => {
                self.self_history = None;
                self.notify_user(crate::tr!(SelfHistoryCancelled), notices::Tone::Info, cx);
                cx.notify();
            }
            SelfHistoryStatus::Failed => {
                self.self_history = None;
                self.notify_user(crate::tr!(SelfHistoryFailed), notices::Tone::Problem, cx);
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
mod presence_tests {
    use super::*;

    #[gpui::test]
    fn availability_is_only_for_a_visible_focused_peer(cx: &mut gpui::TestAppContext) {
        let app = cx.new(WhatsAppApp::new);
        let peer = "1000@s.whatsapp.net";
        let update = |jid: &str| UiEvent::PresenceUpdated {
            jid: jid.to_owned(),
            availability: Availability::Online,
        };
        app.update(cx, |app, cx| {
            app.app_state = AppState::Connected;
            app.visible_chat = Some(peer.into());
            app.selected_chat = Some(peer.into());
            app.window_focused = false;
            app.handle_event(update(peer), cx);
            assert!(app.availability_of(peer).is_none());
            app.window_focused = true;
            app.handle_event(update("2000@s.whatsapp.net"), cx);
            assert!(!app.presence.needs_expiry());
            app.handle_event(update(peer), cx);
            assert_eq!(app.availability_of(peer), Some(&Availability::Online));
            app.handle_event(
                UiEvent::PresenceUpdated {
                    jid: peer.to_owned(),
                    availability: Availability::Unknown,
                },
                cx,
            );
            assert!(!app.presence.needs_expiry());
            app.account_jid = Some(peer.into());
            app.handle_event(update(peer), cx);
            assert!(app.availability_of(peer).is_none());
        });
    }
}

#[cfg(test)]
mod group_sync_tests {
    use super::*;

    #[gpui::test]
    fn leaving_keeps_history_and_rejoining_rechecks_posting(cx: &mut gpui::TestAppContext) {
        let app = cx.new(WhatsAppApp::new);
        app.update(cx, |app, cx| {
            let jid = "123456@g.us".to_owned();
            let membership = |joined| UiEvent::GroupMembershipChanged {
                jid: jid.clone(),
                joined,
            };
            app.handle_event(membership(true), cx);
            let row = app.find_chat(&jid).unwrap();
            assert!(row.last_message_time.is_some());
            assert!(row.messages.is_empty());
            app.ensure_invited_group(&jid, "Test".to_owned());
            assert_eq!(app.find_chat(&jid).unwrap().name, "Test");
            app.selected_chat = Some(jid.clone());
            app.rosters_in_flight.insert(jid.clone());
            app.handle_event(membership(false), cx);
            assert!(app.finish_stale_roster(&jid));
            assert_eq!(
                app.group_members(&jid).unwrap().posting_blocked,
                Some(velo_core::PostingBlock::NotMember)
            );
            assert!(app.find_chat(&jid).is_some());
            app.handle_event(membership(true), cx);
            assert!(app.group_members(&jid).is_none());
            assert_eq!(app.chats.iter().filter(|chat| chat.jid == jid).count(), 1);
            app.visible_chat = Some(jid.clone());
            app.handle_event(UiEvent::GroupChatRemoved { jid: jid.clone() }, cx);
            assert!(app.find_chat(&jid).is_none());
            assert!(app.selected_chat.is_none());
        });
    }
}

#[cfg(test)]
mod channel_tests {
    use super::*;

    #[gpui::test]
    fn unfollow_removes_open_channel_without_a_complete_page(cx: &mut gpui::TestAppContext) {
        let app = cx.new(WhatsAppApp::new);
        app.update(cx, |app, cx| {
            let jid = "123@newsletter".to_owned();
            let other = "456@newsletter";
            for id in [jid.as_str(), other] {
                app.chats
                    .push(Arc::new(Chat::from_store(id.into(), "Channel".into(), 0)));
            }
            app.selected_chat = Some(jid.clone());
            app.visible_chat = Some(jid.clone());
            app.handle_event(UiEvent::ChannelRemoved { jid: jid.clone() }, cx);
            assert!(app.find_chat(&jid).is_none());
            assert!(app.find_chat(other).is_some());
            assert!(app.selected_chat.is_none());
        });
    }
}

#[cfg(test)]
mod self_chat_tests {
    use super::*;

    #[gpui::test]
    fn self_history_request_keeps_existing_notes(cx: &mut gpui::TestAppContext) {
        let app = cx.new(WhatsAppApp::new);
        app.update(cx, |app, cx| {
            let lid = "123456789@lid";
            app.account_jid = Some("15550100199:57@s.whatsapp.net".into());
            app.account_lid = Some("123456789:57@lid".into());
            let mut chat = Chat::from_store(lid.into(), "You".into(), 0);
            let mut note = ChatMessage::new_outgoing("phone".into(), "saved".into());
            note.status = velo_core::MessageStatus::Sent;
            chat.add_message(note);
            app.chats.push(Arc::new(chat));
            app.handle_event(
                UiEvent::SelfHistoryProgress {
                    jid: lid.into(),
                    recovered: 25,
                    status: SelfHistoryStatus::Running,
                },
                cx,
            );
            assert_eq!(app.self_history_recovered_for(lid), Some(25));
            app.handle_event(
                UiEvent::SelfHistoryProgress {
                    jid: lid.into(),
                    recovered: 50,
                    status: SelfHistoryStatus::Done,
                },
                cx,
            );
            assert_eq!(app.self_history_recovered_for(lid), None);
            assert!(app.self_history.is_none());
            for status in [SelfHistoryStatus::Cancelled, SelfHistoryStatus::Failed] {
                app.handle_self_history_progress(lid.into(), 0, SelfHistoryStatus::Running, cx);
                app.handle_self_history_progress(lid.into(), 0, status, cx);
                assert!(app.self_history.is_none());
                let chat = app.find_chat(lid).unwrap();
                assert_eq!(chat.messages.len(), 1);
                assert_eq!(chat.messages[0].id, "phone");
            }
        });
    }

    #[gpui::test]
    fn send_refresh_keeps_older_phone_history(cx: &mut gpui::TestAppContext) {
        let app = cx.new(WhatsAppApp::new);
        app.update(cx, |app, cx| {
            let lid = "123456789@lid";
            app.account_jid = Some("15550100199:57@s.whatsapp.net".into());
            app.account_lid = Some("123456789:57@lid".into());
            let mut chat = Chat::from_store(lid.into(), "Ana".into(), 2);
            let mut old = ChatMessage::new_outgoing("phone".into(), "earlier".into());
            old.status = velo_core::MessageStatus::Sent;
            chat.add_message(old);
            app.chats.push(Arc::new(chat));
            let mut sent = ChatMessage::new_outgoing("desktop".into(), "new".into());
            app.add_message_to_chat(lid, sent.clone(), cx);
            sent.status = velo_core::MessageStatus::Sent;
            let mut refresh = Chat::from_store(lid.into(), "Ana".into(), 2);
            refresh.history_complete = true;
            refresh.add_message(sent);
            app.handle_event(
                UiEvent::HistoryLoaded {
                    chats: vec![refresh],
                    complete: false,
                    next: None,
                },
                cx,
            );
            let chat = app.find_chat(lid).unwrap();
            assert_eq!(chat.messages.len(), 2);
            assert!(chat.messages.iter().any(|m| m.id == "phone"));
            let new = chat.messages.iter().find(|m| m.id == "desktop").unwrap();
            assert_eq!(new.status, velo_core::MessageStatus::Sent);
        });
    }
}

#[cfg(test)]
mod avatar_tests {
    use super::*;

    #[gpui::test]
    fn optimistic_send_then_delayed_history_keeps_the_projected_avatar(
        cx: &mut gpui::TestAppContext,
    ) {
        let jid = "avatar-send@example.invalid";
        let app = cx.new(WhatsAppApp::new);
        app.update(cx, |app, cx| {
            let mut previous = Chat::from_store(jid.into(), "Synthetic contact".into(), 0);
            previous.avatar_picture_id = Some("previous".into());
            previous.avatar_cache_key = Some("a-previous".into());
            previous.avatar_loaded = true;
            let mut current = previous.clone();
            current.resolve_avatar(Some("current".into()));
            current.ready_avatar("a-current".into());
            app.chats.push(Arc::new(current));
            // The actual optimistic state mutation used by send_quoted. No
            // session exists, so this fixture cannot send a network message.
            assert!(app.client.is_none());
            assert!(app.add_message_to_chat(
                jid,
                ChatMessage::new_outgoing("synthetic-send".into(), "hello".into()),
                cx
            ));
            app.handle_event(
                UiEvent::HistoryLoaded {
                    chats: vec![previous.clone()],
                    complete: false,
                    next: None,
                },
                cx,
            );
            let chat = app.find_chat(jid).unwrap();
            let row = super::super::chat_row::ChatRow::new(chat, None, None, false);
            assert_eq!(row.avatar_key.as_deref(), Some("a-current"));
            assert!(
                chat.messages
                    .iter()
                    .any(|message| message.id == "synthetic-send")
            );
            app.handle_event(
                UiEvent::AvatarsResolved {
                    resolutions: vec![velo_core::AvatarResolution {
                        jid: jid.into(),
                        outcome: velo_core::AvatarOutcome::NotFound,
                    }],
                },
                cx,
            );
            app.handle_event(
                UiEvent::HistoryLoaded {
                    chats: vec![previous],
                    complete: false,
                    next: None,
                },
                cx,
            );
            assert_eq!(
                app.find_chat(jid).unwrap().avatar_cache_key.as_deref(),
                Some("a-current"),
                "older queued removal metadata cannot clear newer readiness"
            );
            app.handle_event(
                UiEvent::AvatarReady {
                    jid: jid.into(),
                    key: String::new(),
                },
                cx,
            );
            assert!(app.find_chat(jid).unwrap().avatar_cache_key.is_none());
        });
    }
}
