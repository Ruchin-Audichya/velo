//! Playback and download of message media.
//!
//! Audio, video and image share one owner because they compete for the same
//! output device and the same "what is playing right now" slot.

use super::*;
use gpui::AppContext as _;
use velo_core::MediaType;

pub(crate) type DocumentScope = (String, String, String);

/// How many downloads may run before an automatic one has to wait.
const MAX_AUTO_DOWNLOADS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DestinationForFile {
    Cache,
    PreviewPdf,
    /// The system's own program for it, as soon as it is here.
    Open,
    Downloads,
    QuietDownloads,
    /// [`Self::Cache`] for a file nobody asked for by hand: a failure is
    /// logged rather than said.
    QuietCache,
    SaveAs,
    Clipboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilePhase {
    Fetching,
    Paused,
    Saving,
    Failed,
}

struct DocumentAttempt {
    id: u64,
    destination: DestinationForFile,
    phase: FilePhase,
    progress: Option<Entity<super::transfer_meter::Meter>>,
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
}

/// The destination belongs to one attempt. A failure retains only enough to
/// retry explicitly. A later click can choose a different action.
#[derive(Default)]
pub(super) struct DocumentTransfers {
    serial: u64,
    rows: HashMap<DocumentScope, DocumentAttempt>,
}

impl DocumentTransfers {
    pub(super) fn clear(&mut self) {
        // Dropping the senders releases waiting receivers, also on logout.
        self.rows.clear();
    }

    fn key(&self, scope: &DocumentScope) -> DocumentScope {
        // Connected can precede identity hydration within the same account
        // epoch. A reset clears every row before changing accounts.
        if scope.0 != "|" && !self.rows.contains_key(scope) {
            let initial = document_scope_key("|", &scope.1, &scope.2);
            if self.rows.contains_key(&initial) {
                return initial;
            }
        }
        scope.clone()
    }

    fn begin(
        &mut self,
        scope: &DocumentScope,
        destination: DestinationForFile,
    ) -> Option<(u64, tokio::sync::oneshot::Receiver<()>)> {
        let key = self.key(scope);
        if self
            .rows
            .get(&key)
            .is_some_and(|a| a.phase != FilePhase::Failed)
        {
            return None;
        }
        self.rows.remove(&key);
        self.serial = self.serial.wrapping_add(1);
        let (cancel, cancelled) = tokio::sync::oneshot::channel();
        self.rows.insert(
            scope.clone(),
            DocumentAttempt {
                id: self.serial,
                destination,
                phase: FilePhase::Fetching,
                progress: None,
                cancel: Some(cancel),
            },
        );
        Some((self.serial, cancelled))
    }

    fn saving(&mut self, scope: &DocumentScope, id: u64) -> bool {
        let Some(row) = self
            .rows
            .get_mut(scope)
            .filter(|a| a.id == id && a.phase == FilePhase::Fetching)
        else {
            return false;
        };
        row.progress = None;
        row.phase = FilePhase::Saving;
        row.cancel = None;
        true
    }

    // Cancel only our waiter. Resume reattaches to the shared daemon
    // download or reads its cache, with a fresh attempt id.
    fn pause(&mut self, scope: &DocumentScope, id: u64) {
        if let Some(row) = self.rows.get_mut(scope)
            && row.id == id
            && row.phase == FilePhase::Fetching
            && let Some(cancel) = row.cancel.take()
        {
            row.phase = FilePhase::Paused;
            row.progress = None;
            let _ = cancel.send(());
        }
    }

    fn dismiss(&mut self, scope: &DocumentScope, id: u64) -> Option<DestinationForFile> {
        let row = self.rows.get(scope)?;
        if row.id != id || row.phase == FilePhase::Saving {
            return None;
        }
        let attempt = self.rows.remove(scope)?;
        if let Some(cancel) = attempt.cancel {
            let _ = cancel.send(());
        }
        matches!(attempt.phase, FilePhase::Failed | FilePhase::Paused)
            .then_some(attempt.destination)
    }

    fn finish(&mut self, scope: &DocumentScope, id: u64, failed: bool) -> bool {
        let Some(row) = self
            .rows
            .get_mut(scope)
            .filter(|a| a.id == id && matches!(a.phase, FilePhase::Fetching | FilePhase::Saving))
        else {
            return false;
        };
        if failed {
            row.progress = None;
            row.phase = FilePhase::Failed;
            row.cancel = None;
        } else {
            self.rows.remove(scope);
        }
        true
    }
}

enum FileSource {
    Bytes(Arc<Vec<u8>>),
    Remote(
        tokio::sync::oneshot::Receiver<Result<Arc<Vec<u8>>, Failure>>,
        Option<Entity<super::transfer_meter::Meter>>,
    ),
}

/// A voice note whose expensive preparation is running off the UI executor.
///
/// The position and intent are captured here rather than read from
/// `AudioPlayer` when a later speed click arrives: the native player has no
/// loaded samples while preparation is in flight, so reading it would reset a
/// rapid 1x -> 1.5x -> 2x sequence to the beginning.
pub(super) struct PendingAudioPreparation {
    message_id: String,
    source: Arc<Vec<u8>>,
    epoch: usize,
    position: f32,
    was_playing: bool,
}

impl PendingAudioPreparation {
    fn matches(&self, message_id: &str, epoch: usize) -> bool {
        self.epoch == epoch && self.message_id == message_id
    }

    fn resume_snapshot(&self) -> (f32, bool) {
        (self.position, self.was_playing)
    }

    /// Toggle the saved intent and return it when the browser player has
    /// already accepted the clip and is still decoding it.
    fn toggle_playback(&mut self, player_loading: bool) -> Option<bool> {
        self.was_playing = !self.was_playing;
        player_loading.then_some(self.was_playing)
    }

    /// Update the saved seek position and return it when the player can bank
    /// the seek while its browser decode is in flight.
    fn seek(&mut self, fraction: f32, player_loading: bool) -> Option<f32> {
        self.position = fraction.clamp(0.0, 1.0);
        player_loading.then_some(self.position)
    }
}

fn audio_receipt_chat(chats: &[Arc<Chat>], id: &str) -> Option<String> {
    let mut rows = chats.iter().flat_map(|chat| {
        chat.messages
            .iter()
            .filter(move |message| message.id == id)
            .map(move |message| (chat, message))
    });
    let (chat, message) = rows.next()?;
    (!message.is_from_me && rows.next().is_none()).then(|| chat.jid.clone())
}

fn media_identity(data: &Arc<Vec<u8>>) -> usize {
    Arc::as_ptr(data) as usize
}

impl WhatsAppApp {
    /// Let go of the media the conversations are holding beyond their share.
    ///
    /// A message keeps its bytes for as long as its row is loaded, and the
    /// two media budgets that exist bound what is *cached* rather than what
    /// this window is retaining — so a window open for a week grows by every
    /// photo it has ever drawn, and a tab does it against a linear memory
    /// with a ceiling. `Chat::release_media` is the arithmetic; what is here
    /// is the judgement, because a viewport is a front end's and belongs
    /// nowhere near `velo-core`.
    ///
    /// The judgement is two answers. **Which conversation the reader is in** —
    /// one at a time, and every other one is holding bytes nobody can see, so
    /// its allowance is nothing. That is [`Self::retained_chat`] rather than
    /// [`Self::visible_chat`]: the frame reports no conversation whenever
    /// Settings is up, the destination is Status, the viewer is open or the
    /// window is too narrow to draw a chat area, and none of those means the
    /// reader has left the conversation — sweeping on them emptied the very
    /// album somebody had just opened.
    ///
    /// And **what the interface is holding open**: what is playing, what the
    /// viewer is showing, the status update on screen, and whatever a
    /// download is on its way to keep their bytes whatever the budget says,
    /// because releasing those is not eviction — it is taking something away
    /// from somebody looking at it. The fullscreen viewer is stronger still:
    /// it walks a chat's pictures with the arrow keys, and a released row
    /// leaves that album, so nothing is swept while it is up.
    ///
    /// Inside the retained conversation the newest rows keep their bytes and
    /// the rest let go, which is coarser than a viewport: gpui's list hands
    /// no visible range out of its render pass, so what is on screen is not
    /// something this window can ask. A row released out from under a reader
    /// who has scrolled up into an album draws the offer to download that the
    /// renderer already draws for media the daemon never cached, and the
    /// press that accepts it fetches — which is the whole reason the policy
    /// is allowed to be coarse.
    pub(super) fn sweep_retained_media(&mut self, cx: &mut App) {
        self.sweep_retained_media_keeping(None, cx);
    }

    /// The same, with one more row nothing may take.
    ///
    /// For the download that has just landed: the bytes arrive into a row the
    /// reader asked for by pressing on it, and the request that named it may
    /// already have been cleared by the time they do.
    pub(super) fn sweep_retained_media_keeping(&mut self, also: Option<&str>, cx: &mut App) {
        // A viewer open is a reader walking one chat's pictures; see above.
        if self.viewer.read(cx).showing().is_some() {
            return;
        }

        let budget = velo_core::RETAINED_MEDIA_BUDGET_BYTES as usize;
        let retained = self.retained_chat.clone();
        // The rows nothing may take: cloned rather than borrowed because the
        // predicate below runs while `chats` is borrowed mutably.
        let open: Vec<String> = [
            self.active_media.message_id().map(str::to_string),
            self.pending_media_request.clone(),
            self.status_pane.shown().map(str::to_string),
            also.map(str::to_string),
        ]
        .into_iter()
        .flatten()
        .collect();

        let mut released_rows: Vec<String> = Vec::new();
        let mut touched: Vec<String> = Vec::new();
        for chat in &mut self.chats {
            let allowance = if retained.as_deref() == Some(chat.jid.as_str()) {
                budget
            } else {
                0
            };

            // A successful preview may already have been released by the
            // active chat's budget. Rearm it only after leaving that chat;
            // failed/pending attempts must not become network retries.
            if allowance == 0 {
                for message in &chat.messages {
                    if message
                        .media
                        .as_ref()
                        .is_some_and(|media| media.data.is_empty())
                    {
                        let key = (chat.jid.clone(), message.id.clone());
                        if self.channel_preview_attempts.get(&key) == Some(&true) {
                            self.channel_preview_attempts.remove(&key);
                        }
                    }
                }
            }

            // Whether there is anything to do, read before anything is
            // written: writing means `Arc::make_mut`, and a chat shared with
            // a frame in flight is a whole conversation copied. The
            // conversation being read is *designed* to sit under its
            // allowance, so asking only whether it holds releasable bytes
            // would buy that copy on every message it receives.
            let mut held = 0usize;
            let over = chat.messages.iter().rev().any(|message| {
                let Some(media) = message.media.as_ref() else {
                    return false;
                };
                held = held.saturating_add(media.data.len());
                media.is_releasable() && held > allowance && !open.contains(&message.id)
            });
            if !over {
                continue;
            }

            let released = std::sync::Arc::make_mut(chat)
                .release_media(allowance, |message| open.contains(&message.id));
            if released.is_empty() {
                continue;
            }
            debug!(
                "released {} bytes of media across {} rows of {}",
                released.bytes,
                released.rows.len(),
                wacore_binary::jid::observe_str(&chat.jid)
            );
            // A successful payload evicted when leaving a conversation may
            // be restored through the daemon's cache-first download path on
            // return. Failed attempts release no bytes and stay suppressed.
            // Keep the marker for budget eviction within the active chat:
            // otherwise a visible old row could fetch/evict on every repaint.
            if allowance == 0 {
                for id in &released.rows {
                    let key = (chat.jid.clone(), id.clone());
                    if self.channel_preview_attempts.get(&key) == Some(&true) {
                        self.channel_preview_attempts.remove(&key);
                    }
                }
            }
            touched.push(chat.jid.clone());
            released_rows.extend(released.rows);
        }

        // Whoever takes a row's bytes away has to take what was decoded from
        // them too: the picture cache is keyed by message id and holds the
        // `Arc<Image>` gpui tracks animation against, so an entry left behind
        // is the very thing this was trying to stop holding.
        if !released_rows.is_empty() {
            let mut decoded = self.decoded_images.borrow_mut();
            for id in &released_rows {
                decoded.shift_remove(id);
            }
            let mut validation = self.sticker_validation.borrow_mut();
            for id in &released_rows {
                validation.shift_remove(id);
            }
        }
        for jid in touched {
            self.invalidate_message_cache(&jid, cx);
        }
    }

    /// Update a message's media data (used to cache downloaded media)
    fn update_message_media_data(
        &mut self,
        message_id: &str,
        data: Arc<Vec<u8>>,
        cx: &mut Context<Self>,
    ) {
        self.update_chat_media_data(None, message_id, data, false, cx);
    }

    fn update_chat_media_data(
        &mut self,
        chat_jid: Option<&str>,
        message_id: &str,
        data: Arc<Vec<u8>>,
        preview: bool,
        cx: &mut Context<Self>,
    ) {
        // Locate the owning chat through shared references first. Calling
        // `Arc::make_mut` while scanning used to clone every chat in the
        // window, including unrelated conversations, whenever one download
        // completed. Only the target chat needs to become mutable.
        let Some(chat_index) = self.chats.iter().position(|chat| {
            chat_jid.is_none_or(|jid| chat.jid == jid)
                && chat.messages.iter().any(|message| message.id == message_id)
        }) else {
            return;
        };
        let mut touched: Option<(String, bool)> = None;
        {
            let chat = std::sync::Arc::make_mut(&mut self.chats[chat_index]);
            if let Some(msg) = chat.messages.iter_mut().find(|m| m.id == message_id)
                && let Some(ref mut media) = msg.media
            {
                // Bytes and the metadata that describes them, together:
                // decoding a WebP sticker as the `image/jpeg` its poster
                // frame claimed fails every time.
                if preview {
                    media.adopt_server_preview(data);
                } else {
                    media.adopt_full_bytes(data);
                }
                info!("Cached media data for message {}", message_id);
                touched = Some((
                    chat.jid.clone(),
                    !preview && media.media_type == MediaType::Video,
                ));
            }
        }
        if touched.is_some() {
            // Drop any render-cached image built from the old bytes.
            self.decoded_images.borrow_mut().shift_remove(message_id);
            self.sticker_validation
                .borrow_mut()
                .shift_remove(message_id);
        }

        // Through the shared invalidation rather than by poking one cache:
        // the message list is not the only thing derived from these messages,
        // and the status feed — which is — went on serving the version with no
        // bytes in it, so a downloaded update stayed "cannot be shown".
        if let Some((jid, video_bytes)) = touched {
            self.invalidate_message_cache(&jid, cx);
            // This is the other path that adds bytes, and the one that adds
            // them deliberately: a reader working back through an album,
            // pressing download on picture after picture, passes the
            // allowance with no message arriving to notice. The row that
            // just landed is what the press was for, so it is what the sweep
            // may not take — the request that named it is often already
            // cleared by the time the bytes arrive.
            self.sweep_retained_media_keeping(Some(message_id), cx);
            if video_bytes {
                self.request_video_poster(&jid, message_id, cx);
            }
        }
    }
    /// Preserve a successful short play before a user switch clears its evidence.
    pub(super) fn stop_user_media(&mut self) {
        self.observe_audio_playback();
        self.stop_current_media();
    }

    /// Discard playback during teardown or failed preparation, without notifying the UI.
    pub(super) fn stop_current_media(&mut self) {
        self.stop_media_with_poster(true);
    }

    pub(super) fn stop_hidden_media(&mut self) {
        self.stop_media_with_poster(false);
    }

    fn stop_media_with_poster(&mut self, poster: bool) {
        self.audio_player.stop();
        // A stopped tick may still be between its sleep and `entity.update`.
        // Drop the handle before a new preparation starts; otherwise the new
        // playback sees `Some` and refuses to install its own repaint loop,
        // while the old task can then clear the slot underneath it.
        self.playback_tick = None;
        // Invalidate and forget any native preparation that is still running.
        // The detached worker may finish later, but its epoch no longer names
        // the media sink and its result must be dropped.
        self.audio_preparation = None;
        // Name and bytes together, always: this is the whole reason they are
        // one field.
        self.audio = AudioHolder::None;
        // An in-flight lazy download for the stopped media must not autoplay
        // when it completes; user-initiated requests re-set this after the stop.
        self.pending_media_request = None;

        if let ActiveMedia::Video { message_id } = &self.active_media {
            if let Some(player) = self.video_players.get_mut(message_id) {
                if poster {
                    player.stop();
                } else {
                    player.stop_hidden();
                }
            }
            self.video_update_task = None;
        }

        self.active_media = ActiveMedia::None;
        // Whatever was playing is over, so any completion still in flight for
        // it describes a playback that no longer exists. Bumped here rather
        // than where each playback starts, because every start goes through
        // this and "stopped" is exactly when an outstanding completion stops
        // meaning anything.
        self.playback_epoch = self.playback_epoch.wrapping_add(1);
    }

    /// Keep an in-flight download, but revoke playback that has not begun
    /// when its conversation is hidden. A note already playing may continue
    /// while its listener browses; a worker still preparing its first samples
    /// must not start sound behind the chat list, Settings, or Status.
    pub(super) fn cancel_hidden_media_autoplay(&mut self) {
        if self.audio_preparation.is_some() {
            self.stop_user_media();
        } else {
            self.pending_media_request = None;
        }
    }
    /// Get the currently playing audio message ID (if audio is playing)
    pub fn playing_message_id(&self) -> Option<&str> {
        match &self.active_media {
            // `is_active`, which is the same question [`Self::toggle_audio`]
            // asks — and they have to be the same question or the control
            // lies about what tapping it does. `is_playing` is false for the
            // whole of a decode, so a note the browser had accepted but not
            // yet started drew a Play icon while the tap behind it went to
            // `pause()`: the second tap on a control that looked idle was
            // what stopped the note from ever starting.
            //
            // A paused note still renders as paused, which is what this was
            // gated for: `is_active` is playing *or on its way*, and a pause
            // during a decode sets `pending_pause`, which takes it out. Native
            // preparation has the same gap, so use its captured intent until
            // the stream is installed.
            ActiveMedia::Audio { message_id }
                if self.audio_player.is_active()
                    || self.audio_preparation.as_ref().is_some_and(|pending| {
                        pending.message_id == *message_id && pending.was_playing
                    }) =>
            {
                Some(message_id)
            }
            _ => None,
        }
    }
    /// Which clip the player currently holds, playing or paused.
    ///
    /// Distinct from [`Self::playing_message_id`], which is gated on the
    /// stream: progress belongs to whichever note is *loaded*, so a paused
    /// bubble keeps its position instead of snapping back to zero.
    pub fn audio_owner(&self) -> Option<&str> {
        self.audio.message_id()
    }

    /// How far through the loaded voice note playback is, in `0.0..=1.0`.
    pub fn audio_progress(&self) -> f32 {
        self.audio_player.progress()
    }

    /// Seconds played of the loaded voice note.
    pub fn audio_elapsed_secs(&self) -> f32 {
        self.audio_player.elapsed_secs()
    }

    pub fn audio_total_secs(&self) -> f32 {
        self.audio_player.total_secs()
    }

    /// Whether this voice note is being decoded or re-timed off the UI thread.
    ///
    /// The message bubble uses this separately from `is_downloading`: bytes
    /// may already be local while the native player is still preparing them.
    pub fn is_audio_preparing(&self, message_id: &str) -> bool {
        self.audio_preparation
            .as_ref()
            .is_some_and(|pending| pending.message_id == message_id)
            || (self.audio.message_id() == Some(message_id) && self.audio_player.is_loading())
    }

    /// Jump to `fraction` of the way through the loaded voice note.
    ///
    /// Playback continues from there rather than restarting, which is what
    /// makes the waveform a scrub bar and not a progress read-out.
    pub fn seek_audio(&mut self, message_id: &str, fraction: f32, cx: &mut Context<Self>) {
        if let Some(pending) = self
            .audio_preparation
            .as_mut()
            .filter(|pending| pending.message_id == message_id)
        {
            let seek = pending.seek(fraction, self.audio_player.is_loading());
            if let Some(position) = seek {
                self.audio_player.seek(position);
            }
            cx.notify();
            return;
        }
        // Named, not merely "something is loaded": every downloaded voice note
        // draws a scrubbable waveform, and an unnamed seek let a click on one
        // row move the position of whichever clip happened to be loaded.
        if self.audio.message_id() != Some(message_id) {
            return;
        }
        // A clip that ran to its end still owns an open stream, so rewinding
        // its position alone would replay the audio with the UI insisting
        // nothing is playing and no completion left to fire. Scrubbing a
        // finished note means playing it again from the bytes still held.
        if self.audio_player.is_finished()
            && let Some(bytes) = self.audio.note_source(message_id)
        {
            // A finished stream must be rebuilt before it can seek. Keep the
            // requested fraction in the pending snapshot so the worker's
            // completion cannot reset a scrub to zero.
            self.begin_audio_preparation(message_id.to_string(), bytes, fraction, true, cx);
            return;
        }
        self.audio_player.seek(fraction);
        self.ensure_playback_tick(cx);
        cx.notify();
    }

    /// The current playback speed.
    pub fn playback_speed(&self) -> f32 {
        self.playback_speed
    }

    /// Step to the next speed, wrapping at the end.
    ///
    /// The chosen speed outlives the clip: someone who listens at 1.5× means
    /// it for the next note too.
    ///
    /// The samples are re-timed when a clip is prepared, so a change while one
    /// is playing has to prepare it again — from the bytes kept for exactly
    /// this, and resumed where the listener was rather than from the top.
    pub fn cycle_playback_speed(&mut self, cx: &mut Context<Self>) {
        use crate::components::message_bubble::SPEEDS;
        let next = SPEEDS
            .iter()
            .position(|s| (s - self.playback_speed).abs() < f32::EPSILON)
            .map_or(0, |ix| (ix + 1) % SPEEDS.len());
        self.playback_speed = SPEEDS[next];
        let speed = self.playback_speed;
        let _ = crate::labs::update(move |labs| labs.voice_speed = speed);

        // A preparation has no loaded samples on the native player yet, so
        // `progress()` would report zero. Reuse the pending snapshot instead;
        // this is what makes rapid 1x -> 1.5x -> 2x changes resume at the
        // original position rather than jumping back to the start.
        let pending = self.audio_preparation.as_ref().map(|pending| {
            (
                pending.message_id.clone(),
                Arc::clone(&pending.source),
                pending.position,
                pending.was_playing,
            )
        });
        let loaded = self
            .audio
            .message_id()
            .map(str::to_owned)
            .and_then(|message_id| {
                let source = self.audio.note_source(&message_id)?;
                Some((
                    message_id,
                    source,
                    self.audio_player.progress(),
                    self.audio_player.is_active(),
                ))
            });

        if let Some((message_id, source, position, was_playing)) = pending.or(loaded) {
            self.begin_audio_preparation(message_id, source, position, was_playing, cx);
        } else {
            // No voice note is loaded (for example, a video soundtrack owns
            // the sink), so keep the preference for the next voice note.
            self.audio_player.set_speed(self.playback_speed);
        }
        cx.notify();
    }

    /// Repaint while audio plays, so the playhead and clock advance.
    ///
    /// Position is read from the player rather than counted here, so a late
    /// or dropped frame costs smoothness and never accuracy. Stops as soon as
    /// nothing is playing — or is *about* to be: on the web a clip is handed
    /// to the browser to decode and `play` returns before there is any sound,
    /// so a tick that asked only whether audio was playing ended on its first
    /// pass and left the button, the clock and the waveform frozen for the
    /// whole note. `is_loading` is that gap, and it is false everywhere the
    /// decoder is synchronous.
    fn observe_audio_playback(&mut self) {
        if !self.audio_player.take_started() {
            return;
        }
        let ActiveMedia::Audio { message_id } = &self.active_media else {
            return;
        };
        let Some(chat) = audio_receipt_chat(&self.chats, message_id) else {
            return;
        };
        if let Some(client) = &self.client {
            client.mark_audio_played(chat, message_id.clone());
        }
    }

    pub(super) fn ensure_playback_tick(&mut self, cx: &mut Context<Self>) {
        if self.playback_tick.is_some() {
            return;
        }
        let epoch = self.playback_epoch;
        let account = self.client.as_ref().map(|client| client.account());
        self.playback_tick = Some(cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            loop {
                // ~15fps: the playhead only has to look continuous, and a
                // voice note is not worth a frame-rate repaint of the list.
                crate::platform::sleep(std::time::Duration::from_millis(66)).await;
                let running = entity.update(cx, |app, cx| {
                    if app.playback_epoch != epoch
                        || app.client.as_ref().map(|client| client.account()) != account
                    {
                        return false;
                    }
                    // The browser's `play_prepared` returns before
                    // decodeAudioData resolves. Once that promise lands the
                    // player no longer needs the app-level snapshot; while it
                    // is pending, speed changes must continue reading the
                    // saved position instead of the player's zero duration.
                    if !app.audio_player.is_loading() {
                        app.audio_preparation = None;
                    }
                    app.observe_audio_playback();
                    let playing = app.audio_player.is_playing();
                    if playing {
                        cx.notify();
                    }
                    playing || app.audio_player.is_loading()
                });
                match running {
                    Ok(true) => continue,
                    Ok(false) | Err(_) => break,
                }
            }
            let _ = entity.update(cx, |app, _| {
                if app.playback_epoch == epoch {
                    app.playback_tick = None;
                }
            });
        }));
    }

    /// Get the currently playing video message ID (if video is playing)
    pub fn playing_video_id(&self) -> Option<&str> {
        match &self.active_media {
            ActiveMedia::Video { message_id } => Some(message_id),
            _ => None,
        }
    }

    /// Queue decode, output conversion and time-stretching on GPUI's worker.
    ///
    /// Only the final CPAL/WebAudio installation returns to the entity thread.
    /// Every request receives a fresh epoch, so a stopped note, a different
    /// message, or a newer speed change can safely leave its worker running
    /// until it naturally returns without letting it steal the sink.
    fn begin_audio_preparation(
        &mut self,
        message_id: String,
        source: Arc<Vec<u8>>,
        position: f32,
        was_playing: bool,
        cx: &mut Context<Self>,
    ) {
        self.stop_user_media();
        self.pending_media_request = Some(message_id.clone());
        self.audio_player.set_speed(self.playback_speed);
        // On the web this must happen synchronously while the click still has
        // transient user activation. Native unlock is intentionally a no-op.
        self.audio_player.unlock();
        self.audio = AudioHolder::Note {
            message_id: message_id.clone(),
            source: Arc::clone(&source),
        };
        self.active_media = ActiveMedia::Audio {
            message_id: message_id.clone(),
        };

        let epoch = self.playback_epoch;
        let speed = self.playback_speed;
        self.audio_preparation = Some(PendingAudioPreparation {
            message_id: message_id.clone(),
            source: Arc::clone(&source),
            epoch,
            position: position.clamp(0.0, 1.0),
            was_playing,
        });

        // Install the completion sender before the worker starts. Native
        // playback consumes it when its stream starts; the web backend keeps
        // it through its asynchronous decode.
        let completion_rx = self.audio_player.on_complete();
        let bytes = (*source).clone();
        let preparation = cx.background_spawn(async move { AudioPlayer::prepare(bytes, speed) });
        let completed_id = message_id;
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let prepared = preparation.await;
            let _ = entity.update(cx, |app, cx| {
                let Some(pending) = app.audio_preparation.as_ref() else {
                    return;
                };
                if !pending.matches(&completed_id, epoch) {
                    return;
                }
                let pending = app
                    .audio_preparation
                    .take()
                    .expect("audio preparation checked immediately above");

                match prepared {
                    Ok(prepared) => match app.audio_player.play_prepared(prepared) {
                        Ok(()) => {
                            // `play_prepared` starts at zero. Restore the
                            // snapshot captured before the worker began, then
                            // put a paused note back down if needed.
                            let (position, was_playing) = pending.resume_snapshot();
                            let keep_snapshot = app.audio_player.is_loading();
                            if keep_snapshot {
                                // WebAudio has accepted the bytes but is still
                                // decoding them. Keep the snapshot until the
                                // playback tick observes that decode complete.
                                app.audio_preparation = Some(pending);
                            }
                            app.audio_player.seek(position);
                            if !was_playing {
                                app.audio_player.pause();
                            }
                            app.ensure_playback_tick(cx);

                            let completed_id = completed_id.clone();
                            let completion_epoch = app.playback_epoch;
                            cx.spawn(async move |entity: WeakEntity<Self>, cx| {
                                let _ = completion_rx.await;
                                let _ = entity.update(cx, |app, cx| {
                                    if app.playback_epoch == completion_epoch
                                        && app.active_media.is_playing(&completed_id)
                                    {
                                        app.observe_audio_playback();
                                        app.active_media = ActiveMedia::None;
                                        info!("Audio playback completed");
                                        cx.notify();
                                    }
                                });
                            })
                            .detach();
                        }
                        Err(error) => {
                            error!("Failed to start prepared audio: {error}");
                            app.notify_user(
                                crate::tr!(audio_start_failed, error),
                                crate::app::notices::Tone::Problem,
                                cx,
                            );
                            app.stop_current_media();
                            cx.notify();
                        }
                    },
                    Err(error) => {
                        error!("Failed to prepare audio: {error}");
                        app.notify_user(
                            crate::tr!(audio_prepare_failed, error),
                            crate::app::notices::Tone::Problem,
                            cx,
                        );
                        app.stop_current_media();
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn play_audio(&mut self, message_id: String, audio_data: Vec<u8>, cx: &mut Context<Self>) {
        self.begin_audio_preparation(message_id, Arc::new(audio_data), 0.0, true, cx);
    }
    /// Toggle play/pause for the current audio
    pub fn toggle_audio(
        &mut self,
        message_id: String,
        audio_data: Vec<u8>,
        cx: &mut Context<Self>,
    ) {
        if let Some(pending) = self
            .audio_preparation
            .as_mut()
            .filter(|pending| pending.message_id == message_id)
        {
            // A native preparation has no stream to pause yet, so completion
            // will honour the updated snapshot. WebAudio has already accepted
            // the clip while its decode is pending; forward the same intent so
            // the player applies it as soon as the buffer arrives.
            if let Some(should_play) = pending.toggle_playback(self.audio_player.is_loading()) {
                if should_play {
                    self.audio_player.resume();
                } else {
                    self.audio_player.pause();
                }
            }
            cx.notify();
            return;
        }
        if self.active_media.is_playing(&message_id) && self.active_media.is_audio() {
            // Same message - toggle play/pause. `is_active` rather than
            // `is_playing`: a clip the browser is still decoding is not
            // playing yet but is on its way, and reading that as "resume"
            // ignored the tap and let the decode start what it had just been
            // asked to stop.
            if self.audio_player.is_active() {
                self.audio_player.pause();
            } else {
                self.audio_player.resume();
                // The tick loop ends as soon as playback stops, so a resume
                // has to start a new one or the playhead never moves again.
                self.ensure_playback_tick(cx);
            }
        } else {
            // Different message or not playing - play it
            self.play_audio(message_id, audio_data, cx);
        }
        cx.notify();
    }
    /// Toggle audio playback with lazy loading (download first if needed)
    pub fn toggle_audio_lazy(
        &mut self,
        message_id: String,
        downloadable: DownloadableMedia,
        cx: &mut Context<Self>,
    ) {
        if let Some(pending) = self
            .audio_preparation
            .as_mut()
            .filter(|pending| pending.message_id == message_id)
        {
            if let Some(should_play) = pending.toggle_playback(self.audio_player.is_loading()) {
                if should_play {
                    self.audio_player.resume();
                } else {
                    self.audio_player.pause();
                }
            }
            cx.notify();
            return;
        }
        // If already playing this audio message, just toggle. `is_active`
        // for the same reason as above: a decode in flight is a note on its
        // way, and a tap during it means stop.
        if self.active_media.is_playing(&message_id) && self.active_media.is_audio() {
            if self.audio_player.is_active() {
                self.audio_player.pause();
            } else {
                self.audio_player.resume();
                self.ensure_playback_tick(cx);
            }
            cx.notify();
            return;
        }

        // Here, in the gesture, and not where the sound starts. A browser
        // grants an audio context permission to play only under a transient
        // user activation, and this path downloads the note first — so by the
        // time anything is decoded the click that authorised it has expired.
        // Free where a sound card needs no permission.
        self.audio_player.unlock();

        // A second tap while the first is still in flight downloads the note
        // twice, and both answers still match `pending_media_request` — so the
        // later one calls `play_audio` again and restarts the note from the
        // top under the listener. The image and document paths already claim
        // this slot; the one that autoplays needed it most.
        if !self.begin_download(&message_id, cx) {
            return;
        }

        let Some(client) = &self.client else {
            warn!("Cannot download audio: client is unavailable");
            self.finish_download(&message_id);
            self.notify_user(
                crate::tr!(CannotDownloadAudioWhileDisconnected),
                crate::app::notices::Tone::Problem,
                cx,
            );
            return;
        };
        let download_rx = client.download_downloadable_media(downloadable);

        // Stop any current playback, video included: a playing video must not
        // keep running underneath the download.
        self.stop_user_media();
        self.pending_media_request = Some(message_id.clone());

        let msg_id = message_id.clone();

        info!("Starting audio download for message {}", msg_id);

        // Spawn a GPUI task to await the download result with timeout
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            match download_with_timeout(download_rx).await {
                Ok(data) => {
                    info!("Audio downloaded: {} bytes", data.len());

                    // Cache the downloaded audio and play it
                    let _ = entity.update(cx, |app, cx| {
                        app.finish_download(&msg_id);
                        app.pump_auto_downloads(cx);
                        // Cache the audio data in the message so we don't need to download again
                        app.update_message_media_data(&msg_id, data.clone(), cx);
                        // Autoplay only if the user hasn't started other media
                        // since this download began.
                        if app.pending_media_request.as_deref() == Some(msg_id.as_str()) {
                            // Cloned, as at every other call site: the
                            // player takes the bytes, and a voice note is
                            // small enough that owning one is not the copy
                            // worth avoiding.
                            app.play_audio(msg_id, (*data).clone(), cx);
                        } else {
                            cx.notify();
                        }
                    });
                }
                Err(e) => {
                    error!("Failed to download audio: {}", e);
                    // Said, not only logged: the control goes back to idle
                    // either way, so without this a tap that fetched nothing
                    // is indistinguishable from one that was never noticed.
                    say(
                        &entity,
                        cx,
                        download_notice(crate::tr!(CouldNotDownloadThatAudio), &e),
                    );
                    let _ = entity.update(cx, |app, cx| {
                        app.finish_download(&msg_id);
                        app.pump_auto_downloads(cx);
                        cx.notify();
                    });
                }
            }
        })
        .detach();

        cx.notify();
    }
    /// Play a sound sticker's clip from the start, or stop it.
    ///
    /// Under a name of its own rather than the message's: the bytes that come
    /// back must not replace the sticker's picture, and hearing one is not
    /// listening to a voice note, so the sender is sent no played receipt.
    pub fn play_sticker_sound(
        &mut self,
        message_id: &str,
        sound: DownloadableMedia,
        cx: &mut Context<Self>,
    ) {
        let clip = format!("{message_id}#sound");
        if self.active_media.is_playing(&clip) {
            self.stop_user_media();
            cx.notify();
            return;
        }
        self.toggle_audio_lazy(clip, sound, cx);
    }

    /// Fetch the full image for a bubble whose eager download failed and left
    /// no thumbnail; mirrors the audio lazy-download path (no autoplay, the
    /// cached bytes just render).
    pub fn download_image(
        &mut self,
        chat_jid: String,
        message_id: String,
        downloadable: DownloadableMedia,
        cx: &mut Context<Self>,
    ) {
        self.fetch_image(message_id, downloadable, true, Some(chat_jid), cx);
    }

    fn fetch_image(
        &mut self,
        message_id: String,
        downloadable: DownloadableMedia,
        user_initiated: bool,
        chat_jid: Option<String>,
        cx: &mut Context<Self>,
    ) {
        // A second tap while the first is still in flight would download the
        // same bytes twice; the marker is also what the bubble reads to show
        // that something is happening.
        // The slot is claimed *before* the request goes out. Asking first and
        // checking afterwards meant a double tap issued two daemon downloads
        // and then abandoned the second receiver.
        if !self.begin_download(&message_id, cx) {
            return;
        }
        let preview = downloadable.is_thumbnail;
        let download_rx = {
            let Some(client) = &self.client else {
                warn!("Cannot download image: client is unavailable");
                self.finish_download(&message_id);
                return;
            };
            client.download_downloadable_media(downloadable)
        };

        self.image_downloads_in_flight.insert(message_id.clone());
        let generation = self.document_state_generation;
        let account = self.account_scope();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let result = download_with_timeout(download_rx).await;
            // Carried out of the update rather than said inside it, because
            // `say` needs the same handle this closure is borrowing.
            let mut failed = None;
            let _ = entity.update(cx, |app, cx| {
                if !document_state_matches(
                    app.document_state_generation,
                    &app.account_scope(),
                    generation,
                    &account,
                ) {
                    return;
                }
                app.image_downloads_in_flight.remove(&message_id);
                app.finish_download(&message_id);
                app.pump_auto_downloads(cx);
                if !user_initiated
                    && let Some(chat) = &chat_jid
                    && let Some(success) = app
                        .channel_preview_attempts
                        .get_mut(&(chat.clone(), message_id.clone()))
                {
                    *success = result.is_ok();
                }
                match result {
                    Ok(data) => {
                        info!("Image downloaded: {} bytes", data.len());
                        app.update_chat_media_data(
                            chat_jid.as_deref(),
                            &message_id,
                            data,
                            preview,
                            cx,
                        );
                        // A viewer opened on this picture while its preview
                        // was still downloading found the slot taken and
                        // asked for nothing; with the slot free it asks now,
                        // or it stays on the blurry copy for good.
                        if preview {
                            app.fetch_viewer_picture(cx);
                        }
                    }
                    Err(e) => {
                        error!("Failed to download image: {}", e);
                        failed = Some(download_notice(crate::tr!(CouldNotDownloadThatImage), &e));
                    }
                }
                cx.notify();
            });
            if user_initiated && let Some(reason) = failed {
                say_if_document_current(&entity, cx, generation, &account, reason);
            }
        })
        .detach();
    }

    /// Called only for rows the virtual list lays out. Bound concurrency and
    /// remember failures so repainting cannot create a network retry loop.
    pub(crate) fn improve_channel_preview(
        &mut self,
        chat_jid: String,
        message_id: String,
        cx: &mut Context<Self>,
    ) {
        if !crate::platform::channel_preview::AUTOMATIC
            || self.visible_chat.as_deref() != Some(chat_jid.as_str())
            || !self.is_connected()
            || self.downloads_in_flight.len() >= 2
            || self.is_downloading(&message_id)
            || self.channel_preview_attempts.len() >= 256
            || !chat_jid.ends_with("@newsletter")
        {
            return;
        }
        let Some(chat) = self
            .selected_chat
            .as_ref()
            .filter(|jid| **jid == chat_jid)
            .and_then(|jid| self.find_chat(jid))
        else {
            return;
        };
        let Some(media) = chat
            .messages
            .iter()
            .find(|m| m.id == message_id)
            .and_then(|m| m.media.as_ref())
        else {
            return;
        };
        let Some(downloadable) = media
            .preview_downloadable
            .as_ref()
            .or(media.downloadable.as_ref())
            .filter(|d| {
                media.media_type == velo_core::MediaType::Image
                    && (media.data_is_preview || media.data.is_empty())
                    && d.is_channel_preview_candidate()
            })
            .cloned()
        else {
            return;
        };
        match self
            .channel_preview_attempts
            .entry((chat_jid.clone(), message_id.clone()))
        {
            std::collections::hash_map::Entry::Occupied(_) => return,
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(false);
            }
        }
        self.fetch_image(message_id, downloadable, false, Some(chat_jid), cx);
    }

    fn is_document_transfer_active(&self, chat_jid: &str, message_id: &str) -> bool {
        let scope = document_scope_key(&self.account_scope(), chat_jid, message_id);
        self.document_transfers
            .rows
            .get(&self.document_transfers.key(&scope))
            .is_some_and(|a| a.phase != FilePhase::Failed)
    }

    fn active_document_transfer_count(&self) -> usize {
        self.document_transfers
            .rows
            .values()
            .filter(|a| matches!(a.phase, FilePhase::Fetching | FilePhase::Saving))
            .count()
    }

    /// The daemon runs downloads and sends out of one small pool and refuses
    /// what does not fit. Catching up after a reconnect can bring hundreds of
    /// files at once, so automatic ones take only a few places in it.
    fn has_auto_download_slot(&self) -> bool {
        self.downloads_in_flight.len() + self.active_document_transfer_count() < MAX_AUTO_DOWNLOADS
    }

    /// Start waiting arrivals while there is room. Called as downloads end.
    fn pump_auto_downloads(&mut self, cx: &mut Context<Self>) {
        if self.auto_download_waiting.is_empty() {
            return;
        }
        let labs = crate::labs::current();
        self.auto_download_waiting
            .retain(|(jid, _)| !labs.is_hidden(jid));
        self.pump_auto_downloads_with(labs.auto_download, cx);
    }

    fn pump_auto_downloads_with(
        &mut self,
        auto: crate::labs::AutoDownload,
        cx: &mut Context<Self>,
    ) {
        while self.has_auto_download_slot()
            && let Some((jid, id)) = self.auto_download_waiting.shift_remove_index(0)
        {
            self.maybe_auto_download_with(jid, id, false, auto, cx);
        }
    }

    fn record_auto_download_attempt(&mut self, chat_jid: &str, message_id: &str) -> bool {
        let key = (chat_jid.to_string(), message_id.to_string());
        if self.auto_download_attempts.contains(&key) {
            return false;
        }
        if self.auto_download_attempts.len() >= 512 {
            self.auto_download_attempts.shift_remove_index(0);
        }
        self.auto_download_attempts.insert(key);
        true
    }

    /// Read-only check called from the virtual message list before scheduling a
    /// deferred [`Self::maybe_auto_download_message`].
    pub(crate) fn needs_auto_download(
        &self,
        chat_jid: &str,
        message: &ChatMessage,
        media: &velo_core::MediaContent,
        auto: crate::labs::AutoDownload,
    ) -> bool {
        if !self.is_connected()
            || self.client.is_none()
            || self.visible_chat.as_deref() != Some(chat_jid)
            || (message.is_from_me && !auto.own_media)
            || !auto.includes(&media.media_type)
            || self.awaiting_cached_media(chat_jid, message)
            || self.is_downloading(&message.id)
            || self.is_document_transfer_active(chat_jid, &message.id)
            || self
                .auto_download_attempts
                .iter()
                .chain(&self.auto_download_waiting)
                .any(|(jid, id)| jid == chat_jid && id == &message.id)
        {
            return false;
        }
        let downloadable = media.downloadable.as_ref().is_some_and(|d| !d.is_thumbnail);
        let has_local_bytes = !media.data_is_preview && !media.data.is_empty();
        match media.media_type {
            MediaType::Image | MediaType::Sticker | MediaType::Audio => {
                (media.data_is_preview || media.data.is_empty()) && downloadable
            }
            MediaType::Video => {
                !has_local_bytes
                    && !self.video_players.contains_key(&message.id)
                    && !self.saved_documents.contains_key(&document_scope_key(
                        &self.account_scope(),
                        chat_jid,
                        &message.id,
                    ))
                    && downloadable
            }
            MediaType::Document => {
                !self.saved_documents.contains_key(&document_scope_key(
                    &self.account_scope(),
                    chat_jid,
                    &message.id,
                )) && downloadable
            }
        }
    }

    /// Automatically fetch pending media according to the user's Storage settings.
    pub(crate) fn maybe_auto_download_message(
        &mut self,
        chat_jid: String,
        message_id: String,
        from_render: bool,
        cx: &mut Context<Self>,
    ) {
        let labs = crate::labs::current();
        if labs.is_hidden(&chat_jid) {
            return;
        }
        self.maybe_auto_download_with(chat_jid, message_id, from_render, labs.auto_download, cx);
    }

    fn maybe_auto_download_with(
        &mut self,
        chat_jid: String,
        message_id: String,
        from_render: bool,
        auto: crate::labs::AutoDownload,
        cx: &mut Context<Self>,
    ) {
        if !auto.any_media()
            || !self.is_connected()
            || self.client.is_none()
            || chat_jid == velo_core::STATUS_BROADCAST_JID
            || (from_render && self.visible_chat.as_deref() != Some(chat_jid.as_str()))
        {
            return;
        }
        let Some((media, awaiting, own)) = self.find_chat(&chat_jid).and_then(|chat| {
            chat.messages
                .iter()
                .find(|m| m.id == message_id)
                .filter(|m| {
                    !m.revoked
                        && !crate::labs::hidden_by_delete(m)
                        && (!m.is_from_me || auto.own_media)
                })
                .and_then(|m| {
                    m.media.as_ref().map(|media| {
                        (
                            media.clone(),
                            self.awaiting_cached_media(&chat_jid, m),
                            m.is_from_me,
                        )
                    })
                })
        }) else {
            return;
        };
        if awaiting
            || !auto.includes(&media.media_type)
            || self.is_downloading(&message_id)
            || self.is_document_transfer_active(&chat_jid, &message_id)
        {
            return;
        }
        if !self.has_auto_download_slot() {
            // A row asks again on its next draw. An arrival is announced once,
            // so it waits its turn here.
            if !from_render {
                if self.auto_download_waiting.len() >= 512 {
                    self.auto_download_waiting.shift_remove_index(0);
                }
                self.auto_download_waiting.insert((chat_jid, message_id));
            }
            return;
        }

        let has_local_bytes = !media.data_is_preview && !media.data.is_empty();
        let scope = document_scope_key(&self.account_scope(), &chat_jid, &message_id);
        let mime = media
            .downloadable
            .as_ref()
            .map_or(media.mime_type.as_str(), |d| &d.mime_type);
        let file_name = media
            .file_name
            .clone()
            .unwrap_or_else(|| default_media_name(&message_id, mime));
        // Only a message that has just arrived is written out as a file.
        // What was saved is forgotten when Velo closes and a save never
        // overwrites, so writing from a scroll through old messages would
        // leave another "(1)" copy after every restart. Own media is only
        // fetched into the cache to draw it and replay it, never written out
        // automatically.
        let save_to_downloads = !own
            && !from_render
            && auto.save_to_downloads
            && crate::platform::download::SUPPORTS_SAVED_FILE_ACTIONS;
        let downloadable = media.downloadable.clone().filter(|d| !d.is_thumbnail);

        match media.media_type {
            MediaType::Image => {
                if !has_local_bytes {
                    let Some(dl) = downloadable else { return };
                    if !self.record_auto_download_attempt(&chat_jid, &message_id) {
                        return;
                    }
                    if save_to_downloads {
                        self.fetch_document(
                            scope,
                            file_name,
                            dl,
                            DestinationForFile::QuietDownloads,
                            cx,
                        );
                    } else {
                        self.fetch_image(message_id, dl, false, Some(chat_jid), cx);
                    }
                } else if save_to_downloads && !self.saved_documents.contains_key(&scope) {
                    if !self.record_auto_download_attempt(&chat_jid, &message_id) {
                        return;
                    }
                    self.start_document(
                        scope,
                        file_name,
                        FileSource::Bytes(media.data),
                        DestinationForFile::QuietDownloads,
                        cx,
                    );
                }
            }
            MediaType::Sticker => {
                if !has_local_bytes {
                    let Some(dl) = downloadable else { return };
                    if !self.record_auto_download_attempt(&chat_jid, &message_id) {
                        return;
                    }
                    self.fetch_image(message_id, dl, false, Some(chat_jid), cx);
                }
            }
            MediaType::Audio => {
                if !has_local_bytes {
                    let Some(dl) = downloadable else { return };
                    if !self.record_auto_download_attempt(&chat_jid, &message_id) {
                        return;
                    }
                    self.fetch_auto_audio(
                        chat_jid,
                        message_id,
                        dl,
                        file_name,
                        save_to_downloads,
                        cx,
                    );
                } else if save_to_downloads && !self.saved_documents.contains_key(&scope) {
                    if !self.record_auto_download_attempt(&chat_jid, &message_id) {
                        return;
                    }
                    self.start_document(
                        scope,
                        file_name,
                        FileSource::Bytes(media.data),
                        DestinationForFile::QuietDownloads,
                        cx,
                    );
                }
            }
            MediaType::Video => {
                if has_local_bytes
                    || self.video_players.contains_key(&message_id)
                    || self.saved_documents.contains_key(&scope)
                {
                    return;
                }
                let Some(dl) = downloadable else { return };
                if !self.record_auto_download_attempt(&chat_jid, &message_id) {
                    return;
                }
                if save_to_downloads {
                    self.fetch_document(
                        scope,
                        file_name,
                        dl,
                        DestinationForFile::QuietDownloads,
                        cx,
                    );
                } else {
                    self.fetch_auto_to_cache(chat_jid.clone(), message_id, dl, cx);
                }
            }
            MediaType::Document => {
                if self.saved_documents.contains_key(&scope) {
                    return;
                }
                let Some(dl) = downloadable else { return };
                if !self.record_auto_download_attempt(&chat_jid, &message_id) {
                    return;
                }
                if from_render {
                    self.fetch_auto_to_cache(chat_jid.clone(), message_id, dl, cx);
                    return;
                }
                let destination = if save_to_downloads {
                    DestinationForFile::QuietDownloads
                } else {
                    DestinationForFile::QuietCache
                };
                self.fetch_document(scope, file_name, dl, destination, cx);
            }
        }
    }

    fn fetch_auto_audio(
        &mut self,
        chat_jid: String,
        message_id: String,
        downloadable: DownloadableMedia,
        file_name: String,
        save_to_downloads: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.begin_download(&message_id, cx) {
            return;
        }
        let download_rx = {
            let Some(client) = &self.client else {
                self.finish_download(&message_id);
                return;
            };
            client.download_downloadable_media(downloadable)
        };
        let generation = self.document_state_generation;
        let account = self.account_scope();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let result = download_with_timeout(download_rx).await;
            let _ = entity.update(cx, |app, cx| {
                app.finish_download(&message_id);
                if !document_state_matches(
                    app.document_state_generation,
                    &app.account_scope(),
                    generation,
                    &account,
                ) {
                    return;
                }
                match result {
                    Ok(data) => {
                        app.update_chat_media_data(
                            Some(&chat_jid),
                            &message_id,
                            data.clone(),
                            false,
                            cx,
                        );
                        if save_to_downloads {
                            let scope = document_scope_key(&account, &chat_jid, &message_id);
                            if !app.saved_documents.contains_key(&scope) {
                                app.start_document(
                                    scope,
                                    file_name,
                                    FileSource::Bytes(data),
                                    DestinationForFile::QuietDownloads,
                                    cx,
                                );
                            }
                        }
                    }
                    Err(e) => warn!("Auto-download audio failed: {e}"),
                }
                app.pump_auto_downloads(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Fill the daemon's shared media cache and keep nothing here, so opening
    /// the video or document later needs no download.
    fn fetch_auto_to_cache(
        &mut self,
        chat_jid: String,
        message_id: String,
        downloadable: DownloadableMedia,
        cx: &mut Context<Self>,
    ) {
        if !self.begin_download(&message_id, cx) {
            return;
        }
        let download_rx = {
            let Some(client) = &self.client else {
                self.finish_download(&message_id);
                return;
            };
            client.download_downloadable_media(downloadable)
        };
        let generation = self.document_state_generation;
        let account = self.account_scope();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let result = download_with_timeout(download_rx).await;
            let _ = entity.update(cx, |app, cx| {
                app.finish_download(&message_id);
                if !document_state_matches(
                    app.document_state_generation,
                    &app.account_scope(),
                    generation,
                    &account,
                ) {
                    return;
                }
                match result {
                    Ok(data) => {
                        app.ensure_video_poster_from_bytes(&chat_jid, &message_id, &data, cx);
                    }
                    Err(e) => warn!("Auto-download to cache failed: {e}"),
                }
                app.pump_auto_downloads(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether a download for this message is in flight.
    pub fn is_downloading(&self, message_id: &str) -> bool {
        self.downloads_in_flight.contains(message_id)
    }

    /// Claim the download slot for a message.
    ///
    /// Returns whether the caller owns it — `false` means one is already
    /// running and this tap should be ignored rather than duplicated.
    fn begin_download(&mut self, message_id: &str, cx: &mut Context<Self>) -> bool {
        if !self.downloads_in_flight.insert(message_id.to_string()) {
            return false;
        }
        cx.notify();
        true
    }

    fn finish_download(&mut self, message_id: &str) {
        self.downloads_in_flight.remove(message_id);
    }

    /// Invalidate pending image/document completions when logout keeps the
    /// account identity but ends the session that authorized its downloads.
    pub(super) fn invalidate_document_downloads(&mut self) {
        self.document_state_generation = self.document_state_generation.wrapping_add(1);
        for id in self.image_downloads_in_flight.drain() {
            self.downloads_in_flight.remove(&id);
        }
        self.channel_preview_attempts.clear();
        self.auto_download_attempts.clear();
        self.auto_download_waiting.clear();
        self.saved_documents.clear();
        self.recent_exports.clear();
        self.document_transfers.clear();
    }

    fn pending_photo(&self, scope: &DocumentScope) -> Option<&DownloadableMedia> {
        let message = self
            .find_chat(&scope.1)?
            .messages
            .iter()
            .find(|m| m.id == scope.2)?;
        let media = message.media.as_ref()?;
        if crate::labs::hidden_by_delete(message)
            || !matches!(media.media_type, MediaType::Image | MediaType::Sticker)
            || (!media.data_is_preview && !media.data.is_empty())
        {
            return None;
        }
        media.downloadable.as_ref().filter(|d| !d.is_thumbnail)
    }

    fn start_document(
        &mut self,
        scope: DocumentScope,
        file_name: String,
        source: FileSource,
        destination: DestinationForFile,
        cx: &mut Context<Self>,
    ) {
        let Some((id, cancelled)) = self.document_transfers.begin(&scope, destination) else {
            return;
        };
        let generation = self.document_state_generation;
        // A file export and the chat can share one full-resolution download.
        // Retain the descriptor so a late result cannot replace an edited photo.
        let photo = if matches!(source, FileSource::Remote(..)) {
            self.pending_photo(&scope).cloned()
        } else {
            None
        };
        let mut source = source;
        if let FileSource::Remote(_, meter) = &mut source
            && let Some(row) = self.document_transfers.rows.get_mut(&scope)
        {
            row.progress = meter.take();
        }
        cx.notify();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let fetched = match source {
                FileSource::Bytes(bytes) => Ok(bytes),
                FileSource::Remote(rx, _) => {
                    // Stop waiting and revoke the local save on cancel. The
                    // daemon may finish filling its shared cache independently.
                    let result = futures_lite::future::or(
                        async {
                            let _ = cancelled.await;
                            None
                        },
                        async { Some(download_with_timeout(rx).await) },
                    )
                    .await;
                    let Some(result) = result else { return };
                    result
                }
            };
            let result = match fetched {
                Ok(data) => {
                    let Ok(Some((current_generation, account))) = entity.update(cx, |app, cx| {
                        if !app.document_transfers.saving(&scope, id) {
                            return None;
                        }
                        if let Some(expected) = photo.as_ref()
                            && !data.is_empty()
                            && generation == app.document_state_generation
                            && app.account_scope() == scope.0
                            && app.pending_photo(&scope) == Some(expected)
                        {
                            app.update_chat_media_data(
                                Some(&scope.1),
                                &scope.2,
                                data.clone(),
                                false,
                                cx,
                            );
                        }
                        app.ensure_video_poster_from_bytes(&scope.1, &scope.2, &data, cx);
                        cx.notify();
                        Some((app.document_state_generation, app.account_scope()))
                    }) else {
                        return;
                    };
                    let Some(outcome) = handoff_if_current(
                        current_generation,
                        &account,
                        generation,
                        &scope.0,
                        hand_to_user(cx, file_name, data, destination),
                    )
                    .await
                    else {
                        let _ = entity.update(cx, |app, _| {
                            app.document_transfers.finish(&scope, id, false)
                        });
                        return;
                    };
                    outcome
                }
                Err(e) => Err(download_notice(crate::tr!(CouldNotDownloadThatFile), &e)),
            };
            let _ = entity.update(cx, |app, cx| {
                if !app.document_transfers.finish(&scope, id, result.is_err())
                    || !document_state_matches(
                        app.document_state_generation,
                        &app.account_scope(),
                        generation,
                        &scope.0,
                    )
                {
                    return;
                }
                match result {
                    Ok(crate::platform::download::DownloadOutcome::NativeFile(path)) => {
                        let key = document_scope_key(&app.account_scope(), &scope.1, &scope.2);
                        match destination {
                            DestinationForFile::SaveAs => app.save_file_as(path.clone(), cx),
                            DestinationForFile::Downloads => {
                                app.track_export(&path, cx);
                                let shown = path.file_name().unwrap_or_default().to_string_lossy();
                                app.notify_user(
                                    crate::tr!(saved_as, shown),
                                    notices::Tone::Info,
                                    cx,
                                );
                            }
                            DestinationForFile::QuietDownloads => {
                                app.track_export(&path, cx);
                            }
                            DestinationForFile::Clipboard => {
                                if app.selected_chat.as_deref() == Some(scope.1.as_str())
                                    && let Some(message) =
                                        app.find_chat(&scope.1).and_then(|chat| {
                                            chat.messages.iter().find(|m| {
                                                m.id == scope.2 && !crate::labs::hidden_by_delete(m)
                                            })
                                        })
                                {
                                    Self::copy_file_paths(
                                        vec![path.clone()],
                                        message.content.clone(),
                                        cx,
                                    );
                                }
                            }
                            DestinationForFile::PreviewPdf | DestinationForFile::Open => {
                                // A late response may populate the cache, but must not
                                // open a private document over a different conversation.
                                if app.selected_chat.as_ref() == Some(&scope.1)
                                    && !crate::labs::current().is_hidden(&scope.1)
                                    && app.find_chat(&scope.1).is_some_and(|chat| {
                                        chat.messages.iter().any(|m| {
                                            m.id == scope.2
                                                && !m.revoked
                                                && !crate::labs::hidden_by_delete(m)
                                        })
                                    })
                                {
                                    if destination == DestinationForFile::Open {
                                        file_tiles::show_file(&path, cx);
                                    } else {
                                        crate::platform::pdf::preview(&path, cx);
                                    }
                                }
                            }
                            DestinationForFile::Cache | DestinationForFile::QuietCache => {}
                        }
                        app.saved_documents.insert(key, path);
                    }
                    Ok(crate::platform::download::DownloadOutcome::BrowserDownloadRequested(_)) => {
                    }
                    Err(e) => {
                        if matches!(
                            destination,
                            DestinationForFile::QuietDownloads | DestinationForFile::QuietCache
                        ) {
                            warn!("Auto-download failed: {e}");
                        } else {
                            app.notify_user(e, notices::Tone::Problem, cx);
                        }
                    }
                }
                app.pump_auto_downloads(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn fetch_document(
        &mut self,
        scope: DocumentScope,
        file_name: String,
        downloadable: DownloadableMedia,
        destination: DestinationForFile,
        cx: &mut Context<Self>,
    ) {
        if self
            .document_transfers
            .rows
            .get(&self.document_transfers.key(&scope))
            .is_some_and(|a| a.phase != FilePhase::Failed)
        {
            return;
        }
        let Some(client) = &self.client else {
            self.notify_user(
                crate::tr!(CouldNotDownloadThatFile),
                notices::Tone::Problem,
                cx,
            );
            return;
        };
        let (meter, progress) =
            super::transfer_meter::Meter::subscribe(downloadable.file_length, cx);
        let source = FileSource::Remote(
            client.download_with_progress(downloadable, Some(progress)),
            Some(meter),
        );
        self.start_document(scope, file_name, source, destination, cx);
    }
    /// Identity tuple for a document operation; a message id alone is not
    /// unique across accounts or conversations.
    pub(super) fn account_scope(&self) -> String {
        format!(
            "{}|{}",
            self.account_jid.as_deref().unwrap_or(""),
            self.account_lid.as_deref().unwrap_or("")
        )
    }

    fn document_scope(&self, message_id: &str) -> Option<(String, String, String)> {
        Some(document_scope_key(
            &self.account_scope(),
            self.selected_chat.as_deref()?,
            message_id,
        ))
    }

    fn transfer_key(&self, message_id: &str) -> Option<DocumentScope> {
        if self.document_transfers.rows.is_empty() {
            return None;
        }
        let scope = self.document_scope(message_id)?;
        Some(self.document_transfers.key(&scope))
    }

    pub fn is_document_downloading(&self, message_id: &str) -> bool {
        self.transfer_key(message_id)
            .and_then(|scope| self.document_transfers.rows.get(&scope))
            .is_some_and(|a| a.phase != FilePhase::Failed)
    }

    #[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
    pub(super) fn review_progress(&mut self, cx: &mut App) -> Vec<crate::session::ByteSender> {
        (8..240)
            .step_by(16)
            .map(|ix| {
                let key = document_scope_key(
                    &self.account_scope(),
                    "fixture0@example.invalid",
                    &format!("review-0-{ix}"),
                );
                self.document_transfers
                    .begin(&key, DestinationForFile::Downloads)
                    .unwrap();
                let (meter, tx) = super::transfer_meter::Meter::subscribe(8_000_000, cx);
                self.document_transfers.rows.get_mut(&key).unwrap().progress = Some(meter);
                tx
            })
            .collect()
    }

    /// One download as a tile shows it: running with `bytes` of it here, or
    /// with none failed.
    #[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
    pub(super) fn review_file_transfer(
        &mut self,
        jid: &str,
        id: &str,
        total: u64,
        bytes: Option<u64>,
        cx: &mut App,
    ) {
        let key = document_scope_key(&self.account_scope(), jid, id);
        let (attempt, _) = self
            .document_transfers
            .begin(&key, DestinationForFile::Downloads)
            .unwrap();
        let Some(bytes) = bytes else {
            self.document_transfers.finish(&key, attempt, true);
            return;
        };
        let (meter, progress) = super::transfer_meter::Meter::subscribe(total, cx);
        self.document_transfers.rows.get_mut(&key).unwrap().progress = Some(meter);
        let _ = progress.send((1, bytes));
    }

    #[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
    pub(super) fn review_transfers(&mut self, cx: &mut App) {
        for i in 0..3 {
            let key = document_scope_key(
                &self.account_scope(),
                "fixture0@example.invalid",
                &format!("review-0-{i}"),
            );
            let (id, _) = self
                .document_transfers
                .begin(&key, DestinationForFile::Downloads)
                .unwrap();
            match i {
                0 => {
                    self.document_transfers.finish(&key, id, true);
                }
                1 => self.document_transfers.pause(&key, id),
                _ => {
                    let (meter, progress) = super::transfer_meter::Meter::subscribe(8_000_000, cx);
                    self.document_transfers.rows.get_mut(&key).unwrap().progress = Some(meter);
                    let _ = progress.send((1, 5_040_000));
                }
            }
        }
    }

    pub(crate) fn active_downloads(&self, entity: Entity<Self>, cx: &App) -> Vec<gpui::AnyElement> {
        use gpui_component::ActiveTheme as _;
        let metrics = cx.product().metrics;
        let labs = crate::labs::current();
        let mut attempts = self.document_transfers.rows.iter().collect::<Vec<_>>();
        attempts.sort_unstable_by_key(|(_, row)| std::cmp::Reverse(row.id));
        attempts
            .into_iter()
            .filter_map(|(key, row)| {
                if labs.is_hidden(&key.1)
                    || (matches!(
                        row.destination,
                        DestinationForFile::Clipboard
                            | DestinationForFile::PreviewPdf
                            | DestinationForFile::Open
                    ) && self.selected_chat.as_ref() != Some(&key.1))
                {
                    return None;
                }
                let chat = self.find_chat(&key.1)?;
                let msg = chat
                    .messages
                    .iter()
                    .find(|m| m.id == key.2 && !m.revoked && !crate::labs::hidden_by_delete(m))?;
                let media = msg.media.as_ref()?;
                let title = media
                    .file_name
                    .clone()
                    .unwrap_or_else(|| default_media_name(&key.2, &media.mime_type));
                let controls = self.download_controls(&key.1, &key.2, entity.clone(), false, cx)?;
                Some(
                    div()
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .gap(metrics.space_md())
                        .p(metrics.space_md())
                        .rounded(metrics.radius_lg())
                        .bg(cx.theme().primary.opacity(0.09))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().truncate().child(title))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(metrics.text_small())
                                        .text_color(cx.theme().muted_foreground)
                                        .child(chat.name.clone()),
                                ),
                        )
                        .child(controls)
                        .into_any_element(),
                )
            })
            .collect()
    }

    /// Drop one attempt, and with `again` begin a new one to the same end.
    pub(super) fn change_download(
        &mut self,
        key: &DocumentScope,
        attempt: u64,
        again: bool,
        cx: &mut Context<Self>,
    ) {
        let current = document_scope_key(&self.account_scope(), &key.1, &key.2);
        if self.document_transfers.key(&current) != *key {
            return;
        }
        let destination = self.document_transfers.dismiss(key, attempt);
        self.pump_auto_downloads(cx);
        if again && let Some(destination) = destination {
            self.save_media_for_chat(&key.1, &key.2, destination, cx);
        }
        cx.notify();
    }

    pub(super) fn download_on_tile(
        &self,
        jid: &str,
        message_id: &str,
        cx: &App,
    ) -> Option<file_tiles::FileTransfer> {
        use file_tiles::{FileTransfer, TransferHandle, TransferStage};
        if self.document_transfers.rows.is_empty() {
            return None;
        }
        let key = self.document_transfers.key(&document_scope_key(
            &self.account_scope(),
            jid,
            message_id,
        ));
        let row = self.document_transfers.rows.get(&key)?;
        let (stage, label) = match row.phase {
            FilePhase::Fetching => (TransferStage::Running, crate::tr!(Downloading)),
            FilePhase::Saving => (TransferStage::Running, crate::tr!(Saving)),
            FilePhase::Paused => (TransferStage::Paused, crate::tr!(SavePaused)),
            FilePhase::Failed => (TransferStage::Failed, crate::tr!(DownloadFailed)),
        };
        let parts = row
            .progress
            .as_ref()
            .and_then(|meter| meter.read(cx).parts());
        Some(FileTransfer {
            stage,
            label,
            ring: parts.as_ref().map(|parts| parts.ring.clone()),
            amount: parts.map(|parts| parts.amount),
            handle: (row.phase != FilePhase::Saving)
                .then_some(TransferHandle::Download(key, row.id)),
        })
    }

    /// Each surface renders the same commands, scoped to the original
    /// conversation and attempt even if the list is recycled before a click.
    pub(crate) fn download_controls(
        &self,
        jid: &str,
        message_id: &str,
        entity: Entity<Self>,
        compact: bool,
        cx: &App,
    ) -> Option<gpui::AnyElement> {
        use gpui_component::{
            ActiveTheme as _, Sizable as _,
            button::{Button, ButtonVariants as _},
        };
        if self.document_transfers.rows.is_empty() {
            return None;
        }
        let key = self.document_transfers.key(&document_scope_key(
            &self.account_scope(),
            jid,
            message_id,
        ));
        let row = self.document_transfers.rows.get(&key)?;
        let id = row.id;
        let failed = row.phase == FilePhase::Failed;
        let paused = row.phase == FilePhase::Paused;
        let label = match row.phase {
            FilePhase::Fetching => crate::tr!(Downloading),
            FilePhase::Paused => crate::tr!(SavePaused),
            FilePhase::Saving => crate::tr!(Saving),
            FilePhase::Failed => crate::tr!(DownloadFailed),
        };
        let button = |text: &'static str, retry: bool| {
            let entity = entity.clone();
            let key = key.clone();
            Button::new(gpui::SharedString::from(format!(
                "file-{compact}-{id}-{retry}"
            )))
            .small()
            .ghost()
            .label(text)
            .accessibility_label(if !failed && !retry {
                crate::tr!(CancelFileSave)
            } else {
                text
            })
            .tab_stop(true)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                entity.update(cx, |app, cx| app.change_download(&key, id, retry, cx))
            })
        };
        let metrics = cx.product().metrics;
        Some(
            div()
                .flex()
                .items_center()
                .justify_end()
                .flex_wrap()
                .gap(metrics.space_sm())
                .pr(metrics.space_sm())
                .text_size(metrics.text_small())
                .text_color(cx.theme().foreground)
                .when(!failed && !paused, |el| {
                    if let Some(meter) = &row.progress {
                        return el.child(meter.clone());
                    }
                    el.child(crate::components::parts::transfer_ring(
                        format!("ring-download-{id}").into(),
                        cx,
                    ))
                })
                .when(!compact || row.phase == FilePhase::Saving, |el| {
                    el.child(label)
                })
                .when(paused, |el| el.child(button(crate::tr!(ResumeSave), true)))
                .when(
                    row.phase == FilePhase::Fetching && row.progress.is_some(),
                    |el| {
                        let entity = entity.clone();
                        let key = key.clone();
                        el.child(
                            Button::new(("pause-file", id as usize))
                                .label(crate::tr!(PauseSave))
                                .tooltip(crate::tr!(PauseSaveHint))
                                .small()
                                .ghost()
                                .tab_stop(true)
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    entity.update(cx, |app, cx| {
                                        app.document_transfers.pause(&key, id);
                                        app.pump_auto_downloads(cx);
                                        cx.notify();
                                    });
                                }),
                        )
                    },
                )
                .when(failed, |el| el.child(button(crate::tr!(RetryNow), true)))
                .when(row.phase != FilePhase::Saving, |el| {
                    el.child(button(
                        if failed {
                            crate::tr!(DismissTransfer)
                        } else {
                            crate::tr!(Cancel)
                        },
                        false,
                    ))
                })
                .into_any_element(),
        )
    }

    /// The saved native destination for this message in the current chat.
    pub fn saved_document_path(&self, message_id: &str) -> Option<std::path::PathBuf> {
        self.saved_documents
            .get(&self.document_scope(message_id)?)
            .cloned()
    }

    /// An explicit preview must never dispatch a sender-controlled file to
    /// the system shell, even if the MIME type and extension disagree.
    pub fn preview_pdf(&mut self, message_id: &str, cx: &mut Context<Self>) {
        if let Some(path) = self
            .saved_document_path(message_id)
            .filter(|path| path.is_file())
        {
            crate::platform::pdf::preview(&path, cx);
        } else {
            self.save_media_for(message_id, DestinationForFile::PreviewPdf, cx);
        }
    }

    /// Reveal the exact saved file in its containing folder.
    pub fn reveal_saved_document(&mut self, message_id: &str, cx: &mut Context<Self>) {
        let Some(path) = self.saved_document_path(message_id) else {
            return;
        };
        if path.is_file() {
            cx.reveal_path(&path);
        } else if let Some(scope) = self.document_scope(message_id) {
            self.saved_documents.remove(&scope);
            cx.notify();
            self.notify_user(
                crate::tr!(ThatFileIsNoLongerInDownloadsSaveItAgainToShowIt),
                crate::app::notices::Tone::Problem,
                cx,
            );
        }
    }

    /// "Save as…" for a message's file: the save dialog, starting in
    /// Downloads, then a copy of the cached file to wherever was chosen.
    /// A file not yet in the cache is downloaded first and the dialog opens
    /// when it lands, as WhatsApp does.
    pub fn save_media_as(&mut self, message_id: &str, cx: &mut Context<Self>) {
        if let Some(path) = self
            .saved_document_path(message_id)
            .filter(|path| path.is_file())
        {
            self.save_file_as(path, cx);
            return;
        }
        self.save_media_for(message_id, DestinationForFile::SaveAs, cx);
    }

    /// One click: a copy of a message's file in the Downloads folder, with
    /// no dialog. A file not yet fetched is fetched first.
    pub fn download_media(&mut self, message_id: &str, cx: &mut Context<Self>) {
        if let Some(path) = self
            .saved_document_path(message_id)
            .filter(|path| path.is_file())
        {
            self.copy_to_downloads(path, cx);
            return;
        }
        self.save_media_for(message_id, DestinationForFile::Downloads, cx);
    }

    /// Copy `source` into Downloads under its own name, never over a file.
    #[cfg(not(target_family = "wasm"))]
    pub fn copy_to_downloads(&mut self, source: std::path::PathBuf, cx: &mut Context<Self>) {
        let generation = self.document_state_generation;
        let account = self.account_scope();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let copied = cx
                .background_spawn(async move {
                    let folder = crate::platform::files::downloads()?;
                    crate::platform::files::copy_unique(&folder, &source)
                        .map_err(|error| error.to_string())
                })
                .await;
            let _ = entity.update(cx, |app, cx| {
                if !document_state_matches(
                    app.document_state_generation,
                    &app.account_scope(),
                    generation,
                    &account,
                ) {
                    return;
                }
                match copied {
                    Ok(target) => {
                        app.track_export(&target, cx);
                        let shown = target
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        app.notify_user(crate::tr!(saved_as, shown), notices::Tone::Info, cx);
                    }
                    Err(error) => app.notify_user(
                        crate::tr!(could_not_save_file, error),
                        notices::Tone::Problem,
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    /// A page hands files to the browser, which saves them itself.
    #[cfg(target_family = "wasm")]
    pub fn copy_to_downloads(&mut self, _source: std::path::PathBuf, _cx: &mut Context<Self>) {}

    /// Ask where to put `source` and copy it there.
    pub fn save_file_as(&mut self, source: std::path::PathBuf, cx: &mut Context<Self>) {
        let name = source
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_string());
        let Some(directory) = crate::platform::download::save_as_directory()
            .or_else(|| source.parent().map(std::path::Path::to_path_buf))
        else {
            return;
        };
        let account = self.account_scope();
        let generation = self.document_state_generation;
        let chosen = cx.prompt_for_new_path(&directory, Some(&name));
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let target = match chosen.await {
                Ok(Ok(Some(target))) => target,
                // Cancelled, or the dialog went away: nothing to say.
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => {
                    warn!("the save dialog failed: {error}");
                    return;
                }
            };
            // The dialog can outlive the account which opened it.
            if entity
                .update(cx, |app, _| {
                    document_state_matches(
                        app.document_state_generation,
                        &app.account_scope(),
                        generation,
                        &account,
                    )
                })
                .ok()
                != Some(true)
            {
                return;
            }
            let copied = cx
                .background_spawn(async move {
                    // The save dialog can return the already open file. Avoid
                    // truncating the source before the copy begins.
                    if let Ok(existing) = target.canonicalize()
                        && source.canonicalize().is_ok_and(|path| path == existing)
                    {
                        return Ok(target);
                    }
                    std::fs::copy(&source, &target)
                        .map(|_| target)
                        .map_err(|error| error.to_string())
                })
                .await;
            let _ = entity.update(cx, |app, cx| {
                if !document_state_matches(
                    app.document_state_generation,
                    &app.account_scope(),
                    generation,
                    &account,
                ) {
                    return;
                }
                match copied {
                    Ok(target) => {
                        app.track_export(&target, cx);
                        let shown = target
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        app.notify_user(crate::tr!(saved_as, shown), notices::Tone::Info, cx);
                    }
                    Err(error) => app.notify_user(
                        crate::tr!(could_not_save_file, error),
                        notices::Tone::Problem,
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    /// Put a picture already in hand into the download cache.
    ///
    /// Distinct from a download, which fetches first: by the time
    /// the viewer can show a picture its bytes are local, and re-fetching
    /// them to save them would cost a round trip for nothing.
    pub(super) fn copy_media_file(&mut self, id: &str, cx: &mut Context<Self>) {
        self.save_media_for(id, DestinationForFile::Clipboard, cx);
    }

    pub(super) fn save_media_for(
        &mut self,
        message_id: &str,
        destination: DestinationForFile,
        cx: &mut Context<Self>,
    ) {
        let Some(jid) = self.selected_chat.clone() else {
            return;
        };
        self.save_media_for_chat(&jid, message_id, destination, cx);
    }

    // Keep explicit user exports visible without indexing unrelated files
    // in the system Downloads folder or persisting paths after logout.
    fn track_export(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        self.recent_exports.retain(|p| p != path);
        self.recent_exports.push_front(path.to_owned());
        self.recent_exports.truncate(256);
        if self.files_open
            && let Some(view) = self.files_view.clone()
        {
            view.update(cx, |v, cx| v.refresh(cx));
        }
    }

    pub(crate) fn save_tile(&mut self, jid: &str, id: &str, cx: &mut Context<Self>) {
        if !crate::labs::current().is_hidden(jid) {
            self.save_media_for_chat(jid, id, DestinationForFile::Downloads, cx);
        }
    }

    fn save_media_for_chat(
        &mut self,
        jid: &str,
        message_id: &str,
        destination: DestinationForFile,
        cx: &mut Context<Self>,
    ) {
        let scope = document_scope_key(&self.account_scope(), jid, message_id);
        let Some(media) = self
            .find_chat(jid)
            .and_then(|chat| {
                chat.messages
                    .iter()
                    .find(|message| message.id == message_id)
            })
            .filter(|message| !message.revoked && !crate::labs::hidden_by_delete(message))
            .and_then(|message| message.media.clone())
        else {
            self.notify_user(
                crate::tr!(AttachmentUnavailable),
                notices::Tone::Problem,
                cx,
            );
            return;
        };

        let mime = media
            .downloadable
            .as_ref()
            .map_or(media.mime_type.as_str(), |media| &media.mime_type);
        let file_name = if media.media_type == MediaType::Sticker {
            format!("sticker-{}", default_media_name(message_id, "image/webp"))
        } else {
            media
                .file_name
                .clone()
                .unwrap_or_else(|| default_media_name(message_id, mime))
        };
        if media.data_is_preview || media.data.is_empty() {
            if let Some(downloadable) = media.downloadable {
                self.fetch_document(scope, file_name, downloadable, destination, cx);
            } else {
                self.notify_user(
                    crate::tr!(AttachmentUnavailable),
                    notices::Tone::Problem,
                    cx,
                );
            }
            return;
        }
        self.start_document(
            scope,
            file_name,
            FileSource::Bytes(media.data),
            destination,
            cx,
        );
    }

    /// Get the video player state for a message (if any)
    pub fn video_player_state(&self, message_id: &str) -> Option<VideoPlayerState> {
        self.video_players.get(message_id).map(|p| p.state())
    }
    /// The small first picture of a video: generated from its file, or kept
    /// from playback.
    pub fn video_poster(&self, message_id: &str) -> Option<Arc<gpui::RenderImage>> {
        self.video_posters
            .image(message_id)
            .or_else(|| self.video_players.get(message_id).and_then(|p| p.poster()))
    }
    /// Get current video frame for a message (if playing).
    /// Returns an `Arc<RenderImage>` — YUV→RGBA was already converted when
    /// the frame was decoded (same pattern Zed uses on Linux).
    pub fn video_current_frame(&self, message_id: &str) -> Option<Arc<gpui::RenderImage>> {
        self.video_players
            .get(message_id)
            .and_then(|p| p.current_frame())
    }
    /// Get or create the decoded image for a message.
    ///
    /// Two reasons this is cached rather than rebuilt per render: GPUI tracks
    /// animation state per `Arc<Image>`, so a fresh one restarts an animated
    /// sticker on every frame; and building one copies the encoded bytes and
    /// makes GPUI decode them again. `update_message_media_data` evicts the
    /// entry when the real bytes replace a preview — see [`Cached`] — so a
    /// stale thumbnail cannot outlive its download.
    /// Uses interior mutability (RefCell) so it can be called during immutable render.
    ///
    /// `None` where `data` is not a still picture — a video's bytes are its
    /// own file once it has been fetched, and nothing decodes those as one.
    /// Answered before the cache is touched, so an MP4 cannot take a slot
    /// from the pictures the cache exists for.
    pub fn get_decoded_image(
        &self,
        message_id: &str,
        media: &MediaContent,
        cx: &App,
    ) -> Option<RetainedImage> {
        let (data, format) = (&media.data, mime_to_image_format(&media.mime_type)?);

        // Keyed by the id *and* what the bytes are, because a message's bytes
        // are not fixed: a preview is replaced by the real picture, and there
        // are two paths that do it — `update_message_media_data`, which
        // evicts, and `fill` on the way in from the daemon, which never
        // reaches this side at all. An entry keyed by the id alone therefore
        // outlived its own download, and `is_viewable` then let the stale
        // thumbnail be opened full screen, until the cache had pushed it out.
        let cached = Cached {
            bytes: data.len(),
            format,
            // The flag the two paths that replace a preview both set. Length
            // and format alone are a signature two different pictures can
            // share, and this is the one difference the replacement always
            // has: `adopt_full_bytes` clears it, on the app's path and on the
            // one that never reaches the app.
            preview: media.data_is_preview,
            identity: media_identity(data),
        };
        // A hit moves the entry to the back, which is what makes the order
        // below least-recently-used rather than insertion order. By
        // insertion, the entry evicted first was as likely as not the one
        // being drawn this frame: the viewer and the status reader both
        // resolve before the list's rows do, so a picture opened full screen
        // was thrown out and rebuilt under itself: animated stickers
        // restarting, and the bytes decoded again, which is the whole of what
        // this cache exists to avoid.
        {
            let mut cache = self.decoded_images.borrow_mut();
            if let Some(at) = cache.get_index_of(message_id) {
                // Unless the bytes behind it have been replaced, in which
                // case the entry describes a picture that is gone and the
                // insert below overwrites it.
                let hit = cache.get_index(at).is_some_and(|(_, (seen, image))| {
                    seen.bytes == cached.bytes
                        && seen.format == cached.format
                        && seen.preview == cached.preview
                        && (seen.identity == cached.identity
                            || image.bytes.as_slice() == data.as_slice())
                });
                if hit {
                    if let Some((_, (seen, _))) = cache.get_index_mut(at) {
                        seen.identity = cached.identity;
                    }
                    let last = cache.len() - 1;
                    cache.move_index(at, last);
                    return cache.get_index(last).map(|(_, (_, image))| image.clone());
                }
            }
        }

        if media.media_type == velo_core::MediaType::Sticker
            && !media.data_is_preview
            && mime_to_image_format(&media.mime_type) == Some(gpui::ImageFormat::Webp)
            && self.sticker_payload_is_valid(message_id, media, cx) != Some(true)
        {
            // Invalid, or still being checked: the bubble draws its
            // placeholder until a verdict says the bytes are safe to decode.
            return None;
        }

        let image = RetainedImage::new(Image::from_bytes(format, data.to_vec()));

        // What is on screen right now, which may not be evicted whatever the
        // order says: dropping it is a rebuild inside the same frame.
        let pinned = [self.viewer.read(cx).current_id(), self.status_pane.shown()];
        let mut cache = self.decoded_images.borrow_mut();

        // Least recently used first, never one that is being drawn, until
        // this one fits — see `DECODED_IMAGE_BUDGET` for why there are two
        // bounds and `MIN_DECODED_IMAGES` for why the byte one gives way.
        let cost = image.cache_cost();
        let mut held = cache.values().fold(0usize, |total, (_, image)| {
            total.saturating_add(image.cache_cost())
        });
        while super::over_budget(held.saturating_add(cost), cache.len()) {
            let Some(at) = cache
                .keys()
                .position(|key| !pinned.contains(&Some(key.as_str())))
            else {
                // Everything left is being drawn — or there is nothing left at
                // all, which is the same answer: this image is larger than the
                // budget and goes in alone. Otherwise never reached, with
                // ceilings this far above the two things that can be pinned;
                // the entry is kept rather than one of them dropped.
                break;
            };
            if let Some((_, evicted)) = cache.shift_remove_index(at) {
                held = held.saturating_sub(evicted.1.cache_cost());
            }
        }

        // Removed before it is inserted, not replaced in place: `insert`
        // keeps an existing key where it is, so a picture decoded now would
        // take the position of the one it replaced and be evicted before
        // entries older than itself — a rebuild, which is the thing this
        // whole path exists to avoid.
        cache.shift_remove(message_id);
        cache.insert(message_id.to_string(), (cached, image.clone()));
        Some(image)
    }

    /// The picture a location or a link preview carried, kept between frames
    /// for the reason [`Self::get_decoded_image`] gives.
    pub fn card_image(&self, message: &ChatMessage) -> Option<RetainedImage> {
        let bytes = message
            .location
            .as_ref()
            .map(|place| &place.thumbnail)
            .or_else(|| message.link_preview.as_ref().map(|link| &link.thumbnail))
            .filter(|bytes| !bytes.is_empty())?;
        self.held_card_image(&message.id, bytes, |_| true)
    }

    /// The picture made from `bytes` once, where `usable` says they are one.
    pub(super) fn held_card_image(
        &self,
        id: &str,
        bytes: &Arc<Vec<u8>>,
        usable: impl FnOnce(&[u8]) -> bool,
    ) -> Option<RetainedImage> {
        /// Each is a few kilobytes, so the count is the whole bound.
        const MAX_CARD_IMAGES: usize = 64;
        let mut cache = self.card_images.borrow_mut();
        if let Some((seen, image)) = cache.get(id)
            && (Arc::ptr_eq(seen, bytes) || seen == bytes)
        {
            return Some(image.clone());
        }
        if !usable(bytes) {
            return None;
        }
        let image = RetainedImage::new(Image::from_bytes(
            gpui::ImageFormat::Jpeg,
            bytes.as_ref().clone(),
        ));
        cache.shift_remove(id);
        if cache.len() >= MAX_CARD_IMAGES {
            cache.shift_remove_index(0);
        }
        cache.insert(id.to_owned(), (Arc::clone(bytes), image.clone()));
        Some(image)
    }

    /// Whether a sticker's bytes are safe to hand to the image decoder:
    /// `Some` with a verdict, or `None` while one is being reached.
    ///
    /// A cache miss starts the check on a background thread and answers
    /// `None` now. The thread leaves its verdict for the next frame and asks
    /// for a repaint; the frame folds it into the cache below.
    fn sticker_payload_is_valid(
        &self,
        message_id: &str,
        media: &MediaContent,
        cx: &App,
    ) -> Option<bool> {
        let finished: Vec<_> = std::mem::take(
            &mut *self
                .sticker_checks_done
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for (id, checked, valid) in finished {
            self.sticker_checks_running.borrow_mut().remove(&id);
            self.remember_sticker_verdict(&id, &checked, valid);
        }
        if let Some(valid) = self.cached_sticker_verdict(message_id, media) {
            return Some(valid);
        }
        if self
            .sticker_checks_running
            .borrow_mut()
            .insert(message_id.to_string())
        {
            let id = message_id.to_string();
            let media = media.clone();
            let done = Arc::clone(&self.sticker_checks_done);
            cx.spawn(async move |cx| {
                let checked = media.clone();
                let valid = cx
                    .background_executor()
                    .spawn(async move {
                        crate::components::message_bubble::sticker_payload_is_valid(&checked)
                    })
                    .await;
                done.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((id, media, valid));
                cx.update(|cx| cx.refresh_windows());
            })
            .detach();
        }
        None
    }

    fn cached_sticker_verdict(&self, message_id: &str, media: &MediaContent) -> Option<bool> {
        let cached = Cached {
            bytes: media.data.len(),
            format: mime_to_image_format(&media.mime_type).unwrap_or(gpui::ImageFormat::Png),
            preview: media.data_is_preview,
            identity: media_identity(&media.data),
        };
        {
            let mut validation = self.sticker_validation.borrow_mut();
            if let Some((seen, valid, bytes)) = validation.get_mut(message_id)
                && seen.bytes == cached.bytes
                && seen.format == cached.format
                && seen.preview == cached.preview
                && (seen.identity == cached.identity || bytes.as_slice() == media.data.as_slice())
            {
                seen.identity = cached.identity;
                return Some(*valid);
            }
        }
        None
    }

    fn remember_sticker_verdict(&self, message_id: &str, media: &MediaContent, valid: bool) {
        let cached = Cached {
            bytes: media.data.len(),
            format: mime_to_image_format(&media.mime_type).unwrap_or(gpui::ImageFormat::Png),
            preview: media.data_is_preview,
            identity: media_identity(&media.data),
        };
        const STICKER_VALIDATION_CACHE_BYTES: usize = 64 * 1024 * 1024;
        if media.data.len() > STICKER_VALIDATION_CACHE_BYTES {
            return;
        }
        let mut validation = self.sticker_validation.borrow_mut();
        let mut held: usize = validation.values().map(|(_, _, bytes)| bytes.len()).sum();
        while validation.len() >= MAX_DECODED_IMAGES
            || held.saturating_add(media.data.len()) > STICKER_VALIDATION_CACHE_BYTES
        {
            let Some((_, (_, _, bytes))) = validation.shift_remove_index(0) else {
                break;
            };
            held = held.saturating_sub(bytes.len());
        }
        validation.insert(
            message_id.to_string(),
            (cached, valid, Arc::clone(&media.data)),
        );
    }

    /// Toggle video playback for a message
    pub fn toggle_video(
        &mut self,
        message_id: String,
        downloadable: Option<DownloadableMedia>,
        cx: &mut Context<Self>,
    ) {
        // Get player state first to determine action
        let player_state = self.video_players.get(&message_id).map(|p| p.state());

        // Here, in the gesture, for the reason the voice note path says it
        // there: a browser grants an audio context permission to play only
        // under a transient user activation, and the first play of a video
        // downloads and demuxes the attachment before any sound starts, so
        // the click that authorised it has long expired by the time
        // `play_track` calls `resume`. What that looks like is a video that
        // plays with no sound at all. Free where a sound card needs no
        // permission, and harmless on the paths that turn out not to need it.
        self.audio_player.unlock();

        match player_state {
            Some(VideoPlayerState::Playing) => {
                // Pause video and its audio
                if let Some(player) = self.video_players.get_mut(&message_id) {
                    player.pause();
                }
                self.audio_player.pause();
                self.active_media = ActiveMedia::None;
                // After the clear, like the two paths that end a playback: a
                // paused player is idle, and a codec session is hardware a
                // browser allows a handful of. `stop` is the one clear that
                // keeps its decoder, because that is where a poster frame is
                // asked for; a pause already has the frame it is showing, and
                // resuming rebuilds from the samples that stay.
                self.release_idle_decoders();
                self.video_update_task = None;
            }
            Some(VideoPlayerState::Paused) => {
                // Pausing cleared active_media, so is_playing alone can't
                // tell "nothing else started" from "another media is live";
                // audio ownership does. Stopping here on resume would drop
                // this video's own paused audio and it would come back mute.
                let owns_audio = self.audio.message_id() == Some(message_id.as_str());
                if !self.active_media.is_playing(&message_id) && !owns_audio {
                    self.stop_user_media();
                }
                self.pending_media_request = Some(message_id.clone());

                let Some(player) = self.video_players.get_mut(&message_id) else {
                    return;
                };
                let needs_audio = player.play();

                self.active_media = ActiveMedia::Video {
                    message_id: message_id.clone(),
                };
                self.start_video_update_task(cx);

                // Another media's start stole the paused sink, or the sound
                // ran out before the picture: a plain resume() would leave
                // this video silent.
                if needs_audio || !owns_audio || self.audio_player.is_finished() {
                    self.start_video_sound(&message_id, cx);
                } else {
                    self.audio_player.resume();
                }
            }
            Some(VideoPlayerState::Idle) | Some(VideoPlayerState::Error) => {
                // Start downloading (or retry on error)
                self.start_video_download(message_id, downloadable, cx);
            }
            Some(VideoPlayerState::Downloading) | Some(VideoPlayerState::Decoding) => {
                // Already on its way — but say again that it is wanted.
                // Leaving the video clears `pending_media_request`, and the
                // completion autoplays on the strength of that alone, so
                // coming back before it finished used to land on a paused
                // first frame with no play control anywhere in the status
                // reader: stuck until the reader was closed and reopened.
                self.pending_media_request = Some(message_id);
            }
            None => {
                // No player yet, start downloading
                self.start_video_download(message_id, downloadable, cx);
            }
        }
        cx.notify();
    }
    /// Full video bytes already held for this message, never the poster.
    fn local_video_bytes(&self, message_id: &str) -> Option<std::sync::Arc<Vec<u8>>> {
        self.video_media(message_id).and_then(|media| {
            (!media.data_is_preview && !media.data.is_empty())
                .then(|| std::sync::Arc::clone(&media.data))
        })
    }

    fn video_cache_key(&self, message_id: &str) -> Option<String> {
        self.video_media(message_id).and_then(|media| {
            media.cache_key.clone().or_else(|| {
                media
                    .downloadable
                    .as_ref()
                    .and_then(|dl| velo_core::download_cache_key(&dl.file_enc_sha256))
            })
        })
    }

    pub(super) fn video_media(&self, message_id: &str) -> Option<&velo_core::MediaContent> {
        let selected = self.selected_chat.as_deref().and_then(|jid| {
            self.find_chat(jid).and_then(|chat| {
                chat.messages
                    .iter()
                    .find(|message| message.id == message_id)
                    .and_then(|message| message.media.as_ref())
            })
        });
        selected
            .or_else(|| {
                self.chats.iter().find_map(|chat| {
                    chat.messages
                        .iter()
                        .find(|message| message.id == message_id)
                        .and_then(|message| message.media.as_ref())
                })
            })
            .filter(|media| media.media_type == MediaType::Video)
    }

    /// Start playback from bytes already here, the local cache, or a download.
    fn start_video_download(
        &mut self,
        message_id: String,
        downloadable: Option<DownloadableMedia>,
        cx: &mut Context<Self>,
    ) {
        // Asked before the fetch, not after it. The decoder is built from the
        // parameter sets, so a browser with no `VideoDecoder` is otherwise
        // discovered once the whole attachment has been downloaded and
        // demuxed, and the bubble draws that as Retry: every press pays the
        // download again to reach the same permanent answer.
        if let Some(reason) = crate::platform::video_decode_unavailable() {
            warn!("not downloading a video: {reason}");
            self.notify_user(reason.to_string(), crate::app::notices::Tone::Problem, cx);
            return;
        }

        let local = self.local_video_bytes(&message_id);
        let cache_key = self.video_cache_key(&message_id);
        let gif = self
            .video_media(&message_id)
            .is_some_and(|media| media.is_animated);
        let cache = self.media_cache();
        if local.is_none() && cache_key.is_none() && downloadable.is_none() {
            warn!("Cannot play video: no local bytes and nothing to download");
            return;
        }
        if local.is_none() && cache_key.is_none() && self.client.is_none() {
            warn!("Cannot download video: client is unavailable");
            return;
        }

        // Before the stop, which is what clears it: asked afterwards, this was
        // always `None`, so the filter below protected nothing.
        let playing = self.playing_video_id().map(str::to_string);

        // Stop any currently playing media (mutual exclusion)
        self.stop_user_media();
        self.pending_media_request = Some(message_id.clone());

        // Evict old video players if the cache is full, sparing the one that
        // was playing, this one, and any still on their way. A player removed
        // mid-flight is one the detached task cannot find when its bytes
        // arrive: `load` and `set_error` both become no-ops, the decoded
        // download is dropped in silence, and the bubble goes back to
        // offering the download it had just made.
        if self.video_players.len() >= MAX_VIDEO_PLAYERS {
            let to_remove: Vec<_> = self
                .video_players
                .iter()
                .filter(|(id, player)| {
                    Some(id.as_str()) != playing.as_deref()
                        && **id != message_id
                        && !matches!(
                            player.state(),
                            VideoPlayerState::Downloading | VideoPlayerState::Decoding
                        )
                })
                .map(|(id, _)| id.clone())
                .take(MAX_VIDEO_PLAYERS / 2)
                .collect();
            for key in to_remove {
                self.video_players.remove(&key);
            }
        }

        // Create or get player and set to downloading
        let player = self.video_players.entry(message_id.clone()).or_default();
        let preparation = player.set_downloading();
        player.set_looping(gif);

        let msg_id = message_id.clone();
        let download_rx = downloadable
            .filter(|_| local.is_none())
            .zip(self.client.as_ref())
            .map(|(downloadable, client)| {
                let (meter, progress) =
                    super::transfer_meter::Meter::subscribe(downloadable.file_length, cx);
                self.viewer_video.meter = Some(meter);
                client.download_with_progress(downloadable, Some(progress))
            });

        // Spawn a GPUI task to reuse local bytes or await the download.
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let data = if let Some(bytes) = local {
                info!("Video reused {} cached bytes", bytes.len());
                Ok(bytes)
            } else if let (Some(cache), Some(key)) = (cache, cache_key) {
                let read = cx.background_spawn({
                    let cache = std::sync::Arc::clone(&cache);
                    let key = key.clone();
                    async move {
                        if cache.defers_message_media() {
                            cache.read_deferred(&key, 256 * 1024 * 1024)
                        } else {
                            cache.read(&key)
                        }
                    }
                });
                match read.await {
                    Ok(bytes) => {
                        info!("Video read {} bytes from the media cache", bytes.len());
                        Ok(bytes)
                    }
                    Err(_) => match download_rx {
                        Some(download_rx) => download_with_timeout(download_rx).await,
                        None => Err(Failure::worth_retrying(
                            "the cached video could not be read",
                        )),
                    },
                }
            } else if let Some(download_rx) = download_rx {
                download_with_timeout(download_rx).await
            } else {
                Err(Failure::worth_retrying("the video is not available"))
            };

            match data {
                Ok(data) => {
                    info!("Video ready: {} bytes", data.len());

                    // Set to decoding state (quick UI update)
                    let current = entity
                        .update(cx, |app, cx| {
                            if !app
                                .video_players
                                .get(&msg_id)
                                .is_some_and(|player| player.owns_preparation(&preparation))
                            {
                                return false;
                            }
                            // Keep the file on the message so a later play
                            // reuses these bytes instead of downloading again.
                            app.update_message_media_data(
                                &msg_id,
                                std::sync::Arc::clone(&data),
                                cx,
                            );
                            if let Some(player) = app.video_players.get_mut(&msg_id) {
                                player.set_decoding();
                            }
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);
                    if !current {
                        return;
                    }

                    let mut decode_result = crate::video::build_decoder(cx, data).await;
                    let audio = decode_result
                        .as_mut()
                        .ok()
                        .and_then(|decoder| decoder.take_audio())
                        .filter(|_| !gif);
                    // Still in the background: a long track is converted for
                    // the speaker before the window hears about it.
                    let track = match audio.clone() {
                        Some(audio) => {
                            cx.background_spawn(async move {
                                AudioPlayer::prepare_track(&audio.samples, audio.sample_rate).ok()
                            })
                            .await
                        }
                        None => None,
                    };

                    // Update only the opening that requested this preparation.
                    let _ = entity.update(cx, |app, cx| {
                        if !app
                            .video_players
                            .get(&msg_id)
                            .is_some_and(|player| player.owns_preparation(&preparation))
                        {
                            return;
                        }
                        match decode_result {
                            Ok(decoder) => {
                                info!(
                                    "Video decoded: {} frames, {:.1}s",
                                    decoder.frame_count(),
                                    decoder.duration().as_secs_f64()
                                );

                                if let Some(player) = app.video_players.get_mut(&msg_id) {
                                    player.load(decoder);

                                    // Store audio in player for replay capability
                                    if let Some(audio) = audio {
                                        player.set_audio(audio);
                                        player.set_track(track);
                                    }
                                    // Don't call play() here - let the first frame render first
                                    // so GPUI can decode the WebP image before playback starts
                                }

                                // Invalidate message cache to force virtual list re-render
                                if let Some(jid) = app.selected_chat.clone() {
                                    app.invalidate_message_cache(&jid, cx);
                                }

                                // Schedule play() for the next frame to allow GPUI to decode the image
                                let msg_id_for_play = msg_id.clone();
                                cx.spawn(async move |entity: WeakEntity<Self>, cx| {
                                    // Wait one frame (~16ms at 60fps) for GPUI to decode the first frame
                                    crate::platform::sleep(std::time::Duration::from_millis(16))
                                        .await;

                                    let _ = entity.update(cx, |app, cx| {
                                        // Skip autoplay when the user started
                                        // other media during download/decode.
                                        if app.pending_media_request.as_deref()
                                            == Some(msg_id_for_play.as_str())
                                            && let Some(player) =
                                                app.video_players.get_mut(&msg_id_for_play)
                                            && player.owns_preparation(&preparation)
                                            && player.state() == VideoPlayerState::Paused
                                        {
                                            let needs_audio = player.play();
                                            app.active_media = ActiveMedia::Video {
                                                message_id: msg_id_for_play.clone(),
                                            };
                                            app.start_video_update_task(cx);

                                            if needs_audio {
                                                app.start_video_sound(&msg_id_for_play, cx);
                                            }
                                        }
                                        cx.notify();
                                    });
                                })
                                .detach();
                            }
                            Err(e) => {
                                error!("Failed to decode video: {}", e);
                                if let Some(player) = app.video_players.get_mut(&msg_id) {
                                    player.set_error(e.to_string());
                                }
                            }
                        }
                        cx.notify();
                    });
                }
                Err(e) => {
                    error!("Failed to download video: {}", e);
                    let _ = entity.update(cx, |app, cx| {
                        if let Some(player) = app
                            .video_players
                            .get_mut(&msg_id)
                            .filter(|player| player.owns_preparation(&preparation))
                        {
                            player.set_error(download_notice(
                                crate::tr!(CouldNotDownloadThatVideo),
                                &e,
                            ));
                        }
                        cx.notify();
                    });
                }
            }
        })
        .detach();

        cx.notify();
    }
}

fn document_scope_key(account: &str, chat: &str, message_id: &str) -> (String, String, String) {
    (account.to_owned(), chat.to_owned(), message_id.to_owned())
}

/// Await a platform handoff only while the download still belongs to this session.
async fn handoff_if_current<T>(
    current_generation: u64,
    current_account: &str,
    expected_generation: u64,
    expected_account: &str,
    handoff: impl std::future::Future<Output = T>,
) -> Option<T> {
    if document_state_matches(
        current_generation,
        current_account,
        expected_generation,
        expected_account,
    ) {
        Some(handoff.await)
    } else {
        None
    }
}

/// Show a document error only to the account session that initiated the operation.
fn say_if_document_current(
    entity: &WeakEntity<WhatsAppApp>,
    cx: &mut gpui::AsyncApp,
    expected_generation: u64,
    expected_account: &str,
    text: String,
) {
    let _ = entity.update(cx, |app, cx| {
        if document_state_matches(
            app.document_state_generation,
            &app.account_scope(),
            expected_generation,
            expected_account,
        ) {
            app.notify_user(text, crate::app::notices::Tone::Problem, cx);
        }
    });
}

/// Compare the epoch and known account identity; an unset identity may hydrate within its epoch.
pub(super) fn document_state_matches(
    current_generation: u64,
    current_account: &str,
    expected_generation: u64,
    expected_account: &str,
) -> bool {
    current_generation == expected_generation
        && (current_account == expected_account || expected_account == "|")
}

// A daemon diagnostic can contain library debug output, paths or URLs.
// Never interpolate it, even for older daemons or unexpected failures.
fn download_notice(what: &str, failure: &crate::session::Failure) -> String {
    let advice = match failure.detail.as_str() {
        "media_offline" | "Client not available" => crate::tr!(MediaOffline),
        _ if failure.retryable => crate::tr!(MediaTryAgain),
        _ => crate::tr!(MediaStorage),
    };
    format!("{what}. {advice}")
}

#[test]
fn media_notice_never_echoes_internal_errors() {
    use crate::session::Failure;
    let reason =
        Failure::worth_retrying("MediaFailure { iq_kind: Some(not_connected), private_url }");
    assert_eq!(
        download_notice("Photo", &reason),
        format!("Photo. {}", crate::tr!(MediaTryAgain))
    );
    assert!(
        download_notice("Photo", &Failure::worth_retrying("media_offline"))
            .contains(crate::tr!(MediaOffline))
    );
    assert!(!download_notice("File", &Failure::permanent("private_path")).contains("private_path"));
}

/// Put a failure in front of the person who asked for it.
///
/// These paths ran to `warn!` and stopped, which on a desktop is a save that
/// quietly did not happen and in a browser is a first tap that does nothing
/// and a second that works. The message is the one the platform wrote, which
/// is why those are phrased for a reader rather than for a log.
fn say(entity: &WeakEntity<WhatsAppApp>, cx: &mut gpui::AsyncApp, text: String) {
    let _ = entity.update(cx, |app, cx| {
        app.notify_user(text, crate::app::notices::Tone::Problem, cx);
    });
}

/// Put a file where the user keeps things, on whichever thread can.
///
/// The desktop write is blocking I/O and belongs off the UI thread. The web
/// one reaches for `document`, which exists on one thread only — and gpui's
/// background executor is a real worker there — so it has to stay. One place
/// asks; the call sites above do not care.
async fn hand_to_user(
    cx: &mut gpui::AsyncApp,
    file_name: String,
    data: std::sync::Arc<Vec<u8>>,
    destination: DestinationForFile,
) -> Result<crate::platform::download::DownloadOutcome, String> {
    let write = move || {
        if matches!(
            destination,
            DestinationForFile::Downloads | DestinationForFile::QuietDownloads
        ) {
            crate::platform::download::save_to_downloads(&file_name, &data)
        } else {
            crate::platform::download::save(&file_name, &data)
        }
    };
    if crate::platform::download::SAVES_OFF_THREAD {
        cx.background_spawn(async move { write() }).await
    } else {
        write()
    }
}

/// Whether these bytes begin like a picture. The ones that do not would leave
/// an empty place where one is announced.
pub(super) fn has_a_size(bytes: &[u8]) -> bool {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .is_ok_and(|reader| reader.into_dimensions().is_ok())
}

pub(super) fn retained_picture(bytes: &[u8]) -> RetainedImage {
    let format = if bytes.starts_with(b"\x89PNG") {
        gpui::ImageFormat::Png
    } else if bytes.starts_with(b"RIFF") {
        gpui::ImageFormat::Webp
    } else {
        gpui::ImageFormat::Jpeg
    };
    RetainedImage::new(Image::from_bytes(format, bytes.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_receipt_identity_refuses_own_or_cross_chat_id_collisions() {
        let mut first = Chat::new("559900000001@s.whatsapp.net".into());
        first.messages.push(ChatMessage::new_incoming(
            "VOICE".into(),
            "sender".into(),
            String::new(),
        ));
        assert_eq!(
            audio_receipt_chat(&[Arc::new(first.clone())], "VOICE"),
            Some(first.jid.clone())
        );
        let mut second = Chat::new("111000011112222@lid".into());
        second
            .messages
            .push(ChatMessage::new_outgoing("VOICE".into(), String::new()));
        assert_eq!(
            audio_receipt_chat(&[Arc::new(second.clone())], "VOICE"),
            None
        );
        assert_eq!(
            audio_receipt_chat(&[Arc::new(first), Arc::new(second)], "VOICE"),
            None
        );
    }

    fn pending(epoch: usize, position: f32, was_playing: bool) -> PendingAudioPreparation {
        PendingAudioPreparation {
            message_id: "voice-1".to_string(),
            source: Arc::new(Vec::new()),
            epoch,
            position,
            was_playing,
        }
    }

    #[test]
    fn speed_restart_preserves_position_and_pause_intent() {
        let pending = pending(7, 0.625, false);

        assert_eq!(pending.resume_snapshot(), (0.625, false));
        assert!(pending.matches("voice-1", 7));
    }

    #[test]
    fn pending_audio_controls_forward_only_while_player_is_loading() {
        let mut pending = pending(7, 0.25, true);

        assert_eq!(pending.toggle_playback(false), None);
        assert_eq!(pending.resume_snapshot(), (0.25, false));
        assert_eq!(pending.toggle_playback(true), Some(true));
        assert_eq!(pending.toggle_playback(true), Some(false));

        assert_eq!(pending.seek(-0.5, false), None);
        assert_eq!(pending.resume_snapshot(), (0.0, false));
        assert_eq!(pending.seek(1.5, true), Some(1.0));
        assert_eq!(pending.resume_snapshot(), (1.0, false));
    }

    #[test]
    fn an_old_preparation_cannot_install_after_a_new_epoch() {
        let pending = pending(8, 0.25, true);

        assert!(!pending.matches("voice-1", 7));
        assert!(!pending.matches("voice-2", 8));
        assert!(pending.matches("voice-1", 8));
    }

    #[gpui::test]
    fn gallery_filters_before_paging_and_excludes_revoked_messages(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let app = cx.update(|cx| cx.new(WhatsAppApp::new));
        app.update(cx, |app, cx| {
            let mut chat = velo_core::Chat::new("gallery@example.invalid".into());
            for i in 0..12 {
                let mut msg =
                    velo_core::ChatMessage::new_outgoing(format!("item-{i}"), String::new());
                msg.timestamp = velo_core::fixtures::at(i);
                let mut media = velo_core::MediaContent::image(
                    std::sync::Arc::default(),
                    "image/jpeg".into(),
                    false,
                );
                if i > 4 {
                    media.media_type = velo_core::MediaType::Video;
                }
                media.caption = Some("Cloud study".into());
                msg.media = Some(media);
                msg.revoked = i == 3;
                chat.messages.push(msg);
            }
            app.chats.push(std::sync::Arc::new(chat));
            for (page, expected) in [
                (0, vec!["item-4", "item-2"]),
                (1, vec!["item-1", "item-0"]),
                (2, vec![]),
            ] {
                let (tiles, total) =
                    app.media_hub("CLOUD", Some(&velo_core::MediaType::Image), page, 2, cx);
                assert_eq!(total, 4);
                assert_eq!(
                    tiles
                        .iter()
                        .map(|t| t.message_id.as_str())
                        .collect::<Vec<_>>(),
                    expected
                );
            }
        });
    }

    #[gpui::test]
    fn leaving_a_chat_rearms_successful_previews_but_preserves_failed_attempts(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let app = cx.update(|cx| cx.new(WhatsAppApp::new));
        app.update(cx, |app, cx| {
            let jid = "120363000000000001@newsletter";
            let full: DownloadableMedia = serde_json::from_value(serde_json::json!({
                "direct_path":"/v/original", "media_key":[], "file_enc_sha256":[],
                "file_sha256":vec![7;32], "file_length":1024, "mime_type":"image/webp",
                "duration_secs":null, "download_type":"image"
            }))
            .unwrap();
            let mut hq = full.clone();
            hq.is_thumbnail = true;
            hq.file_sha256 = vec![8; 32];
            let mut chat = Chat::new(jid.into());
            for (id, success) in [("success", true), ("failed", false)] {
                let mut message =
                    ChatMessage::new_incoming(id.into(), "channel".into(), String::new());
                let mut media =
                    MediaContent::image(Arc::new(vec![1, 2]), "image/jpeg".into(), true)
                        .with_download(Some(full.clone()));
                media.preview_downloadable = Some(hq.clone());
                if success {
                    media.adopt_server_preview(Arc::new(vec![3, 4, 5]));
                }
                message.media = Some(media);
                chat.messages.push(message);
                app.channel_preview_attempts
                    .insert((jid.into(), id.into()), success);
            }
            app.chats = vec![Arc::new(chat)];
            app.retained_chat = Some("other@newsletter".into());
            app.sweep_retained_media(cx);
            assert!(
                app.chats[0].messages[0]
                    .media
                    .as_ref()
                    .unwrap()
                    .data
                    .is_empty()
            );
            assert_eq!(
                app.chats[0].messages[1]
                    .media
                    .as_ref()
                    .unwrap()
                    .data
                    .as_slice(),
                [1, 2]
            );
            assert!(
                !app.channel_preview_attempts
                    .contains_key(&(jid.into(), "success".into()))
            );
            assert!(
                app.channel_preview_attempts
                    .contains_key(&(jid.into(), "failed".into()))
            );
            // Budget eviction inside the visible conversation must not start
            // a cache-read/eviction loop on each subsequent repaint.
            let payload = Arc::new(vec![0; 512 * 1024]);
            let count = velo_core::RETAINED_MEDIA_BUDGET_BYTES as usize / payload.len() + 1;
            let mut chat = Chat::new(jid.into());
            app.channel_preview_attempts.clear();
            for i in 0..count {
                let id = format!("budget-{i}");
                let mut message =
                    ChatMessage::new_incoming(id.clone(), "channel".into(), String::new());
                let mut media =
                    MediaContent::image(Arc::new(Vec::new()), "image/jpeg".into(), true)
                        .with_download(Some(full.clone()));
                media.preview_downloadable = Some(hq.clone());
                media.adopt_server_preview(Arc::clone(&payload));
                message.media = Some(media);
                chat.messages.push(message);
                app.channel_preview_attempts.insert((jid.into(), id), true);
            }
            app.chats = vec![Arc::new(chat)];
            app.retained_chat = Some(jid.into());
            app.sweep_retained_media(cx);
            assert!(
                app.chats[0].messages[0]
                    .media
                    .as_ref()
                    .unwrap()
                    .data
                    .is_empty()
            );
            assert!(
                app.channel_preview_attempts
                    .contains_key(&(jid.into(), "budget-0".into()))
            );
            app.retained_chat = Some("other@newsletter".into());
            app.sweep_retained_media(cx);
            assert!(
                !app.channel_preview_attempts
                    .contains_key(&(jid.into(), "budget-0".into())),
                "a successful budget-evicted preview becomes restorable after leaving"
            );
            // A failed subsequent restoration remains suppressed even though
            // the row still records that its earlier bytes were server HQ.
            app.channel_preview_attempts
                .insert((jid.into(), "budget-0".into()), false);
            app.sweep_retained_media(cx);
            assert_eq!(
                app.channel_preview_attempts
                    .get(&(jid.into(), "budget-0".into())),
                Some(&false)
            );
        });
    }

    #[gpui::test]
    fn cancelling_a_document_releases_the_receiver_and_never_exports_on_retry(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let app = cx.update(|cx| cx.new(WhatsAppApp::new));
        let (first, rx) = tokio::sync::oneshot::channel();
        app.update(cx, |app, cx| {
            app.selected_chat = Some("test@example.invalid".into());
            app.start_document(
                app.document_scope("report").unwrap(),
                "report.pdf".into(),
                FileSource::Remote(rx, None),
                DestinationForFile::SaveAs,
                cx,
            );
            assert!(app.is_document_downloading("report"));
        });
        cx.run_until_parked();
        let (retry, rx) = tokio::sync::oneshot::channel();
        app.update(cx, |app, cx| {
            let scope = app.document_scope("report").unwrap();
            let id = app.document_transfers.rows[&scope].id;
            app.document_transfers.dismiss(&scope, id);
            app.start_document(
                app.document_scope("report").unwrap(),
                "report.pdf".into(),
                FileSource::Remote(rx, None),
                DestinationForFile::Cache,
                cx,
            );
        });
        cx.run_until_parked();
        assert!(first.is_closed());
        assert!(!retry.is_closed());
        drop(retry);
        cx.run_until_parked();
        app.update(cx, |app, _| {
            let scope = app.document_scope("report").unwrap();
            assert!(!app.is_document_downloading("report"));
            assert!(app.saved_documents.is_empty());
            let row = &app.document_transfers.rows[&scope];
            assert_eq!(row.phase, FilePhase::Failed);
            assert_eq!(row.destination, DestinationForFile::Cache);
        });
    }

    #[gpui::test]
    fn logout_releases_image_slots_before_rejecting_late_completions(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let app = cx.update(|cx| cx.new(WhatsAppApp::new));
        app.update(cx, |app, _| {
            app.downloads_in_flight
                .extend(["image".into(), "audio".into()]);
            app.image_downloads_in_flight.insert("image".into());
            app.channel_preview_attempts
                .insert(("channel@newsletter".into(), "image".into()), false);
            let generation = app.document_state_generation;
            let account = app.account_scope();
            app.invalidate_document_downloads();
            assert!(!app.is_downloading("image"));
            assert!(app.is_downloading("audio"));
            assert!(app.channel_preview_attempts.is_empty());
            assert!(!document_state_matches(
                app.document_state_generation,
                &app.account_scope(),
                generation,
                &account
            ));
        });
    }

    #[gpui::test]
    fn downloaded_photo_replaces_only_the_matching_unrevoked_preview(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let app = cx.update(|cx| cx.new(WhatsAppApp::new));
        app.update(cx, |app, cx| {
            let scope = document_scope_key(&app.account_scope(), "fixture@example.invalid", "pic");
            let mut message = velo_core::fixtures::message("pic", "fixture", "");
            let mut photo = MediaContent::image(Arc::new(vec![0]), "image/jpeg".into(), true);
            let download = DownloadableMedia {
                direct_path: "/sample".into(),
                media_key: vec![],
                file_enc_sha256: vec![],
                file_sha256: vec![],
                static_url: None,
                is_thumbnail: false,
                file_length: 3,
                mime_type: "image/png".into(),
                duration_secs: None,
                download_type: wacore::download::MediaType::Image,
            };
            photo.downloadable = Some(download.clone());
            message.media = Some(photo);
            let mut chat = Chat::new(scope.1.clone());
            chat.messages.push(message);
            app.chats.push(Arc::new(chat));
            assert_eq!(app.pending_photo(&scope), Some(&download));
            Arc::make_mut(&mut app.chats[0]).messages[0].revoked = true;
            assert!(app.pending_photo(&scope).is_none());
            Arc::make_mut(&mut app.chats[0]).messages[0].revoked = false;
            app.update_chat_media_data(
                Some(&scope.1),
                &scope.2,
                Arc::new(vec![1, 2, 3]),
                false,
                cx,
            );
            assert!(app.pending_photo(&scope).is_none());
            let media = app.chats[0].messages[0].media.as_ref().unwrap();
            assert_eq!(media.mime_type, "image/png");
            assert!(!media.data_is_preview);
        });
    }

    #[gpui::test]
    fn a_channel_image_completion_updates_only_its_own_chat(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let app = cx.update(|cx| cx.new(WhatsAppApp::new));
        app.update(cx, |app, cx| {
            let mut chats = Vec::new();
            for jid in [
                "120363000000000001@newsletter",
                "120363000000000002@newsletter",
            ] {
                let mut chat = Chat::new(jid.into());
                let mut message =
                    ChatMessage::new_incoming("42".into(), "channel".into(), String::new());
                message.media = Some(MediaContent::image(
                    Arc::new(vec![1]),
                    "image/jpeg".into(),
                    true,
                ));
                chat.messages.push(message);
                chats.push(Arc::new(chat));
            }
            app.chats = chats;
            app.update_chat_media_data(
                Some("120363000000000002@newsletter"),
                "42",
                Arc::new(vec![2, 3]),
                false,
                cx,
            );
            assert_eq!(
                app.chats[0].messages[0]
                    .media
                    .as_ref()
                    .unwrap()
                    .data
                    .as_slice(),
                [1]
            );
            assert_eq!(
                app.chats[1].messages[0]
                    .media
                    .as_ref()
                    .unwrap()
                    .data
                    .as_slice(),
                [2, 3]
            );
            app.update_chat_media_data(
                Some("120363000000000002@newsletter"),
                "42",
                Arc::new(vec![4, 5]),
                true,
                cx,
            );
            let preview = app.chats[1].messages[0].media.as_ref().unwrap();
            assert!(
                preview.data_is_preview,
                "HQ bytes must not masquerade as the original"
            );
            assert_eq!(preview.mime_type, "image/jpeg");
            assert_eq!(preview.data.as_slice(), [4, 5]);
            assert_eq!(
                app.chats[0].messages[0]
                    .media
                    .as_ref()
                    .unwrap()
                    .data
                    .as_slice(),
                [1]
            );
        });
    }

    #[gpui::test]
    fn hiding_a_chat_cancels_pending_autoplay_without_cancelling_download(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let app = cx.update(|cx| cx.new(WhatsAppApp::new));
        app.update(cx, |app, _| {
            app.downloads_in_flight.insert("voice-1".into());
            app.pending_media_request = Some("voice-1".into());
            app.audio_preparation = Some(pending(app.playback_epoch, 0.5, true));
            app.active_media = ActiveMedia::Audio {
                message_id: "voice-1".into(),
            };
            let epoch = app.playback_epoch;

            app.cancel_hidden_media_autoplay();

            assert!(app.downloads_in_flight.contains("voice-1"));
            assert!(app.pending_media_request.is_none());
            assert!(app.audio_preparation.is_none());
            assert!(matches!(app.active_media, ActiveMedia::None));
            assert_eq!(app.playback_epoch, epoch.wrapping_add(1));
        });
    }

    #[gpui::test]
    fn hiding_a_chat_keeps_audio_that_was_already_playing(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let app = cx.update(|cx| cx.new(WhatsAppApp::new));
        app.update(cx, |app, _| {
            app.downloads_in_flight.insert("voice-1".into());
            app.pending_media_request = Some("voice-1".into());
            app.active_media = ActiveMedia::Audio {
                message_id: "voice-1".into(),
            };
            let epoch = app.playback_epoch;

            app.cancel_hidden_media_autoplay();

            assert!(app.downloads_in_flight.contains("voice-1"));
            assert!(app.pending_media_request.is_none());
            assert!(matches!(app.active_media, ActiveMedia::Audio { .. }));
            assert_eq!(app.playback_epoch, epoch);
        });
    }

    fn synthetic_downloadable(mime_type: &str, hash_byte: u8) -> DownloadableMedia {
        DownloadableMedia {
            direct_path: "/v/synthetic".into(),
            media_key: vec![1; 32],
            file_enc_sha256: vec![hash_byte; 32],
            file_sha256: vec![2; 32],
            static_url: None,
            is_thumbnail: false,
            file_length: 1024,
            mime_type: mime_type.into(),
            duration_secs: None,
            download_type: wacore::download::MediaType::Image,
        }
    }

    // `recording_test_session` and its socket pair exist on Linux only.
    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn auto_download_gates_categories_and_covers_own_but_ignores_status_and_revoked(
        cx: &mut gpui::TestAppContext,
    ) {
        let path = std::env::temp_dir().join(format!(
            "velo-auto-download-test-{}.sock",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let endpoint = velo_ipc::Endpoint::connect_at(&path).unwrap();
        let (_peer, _) = listener.accept().unwrap();

        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let app = cx.update(|cx| {
            cx.new(|cx| {
                let mut app = WhatsAppApp::new(cx);
                app.client = Some(crate::session::Session::recording_test_session(endpoint));
                app.app_state = AppState::Connected;
                app.visible_chat = Some("peer@example.invalid".into());
                app.selected_chat = Some("peer@example.invalid".into());
                app
            })
        });

        let auto = crate::labs::AutoDownload {
            photos: true,
            audio: true,
            videos: true,
            documents: true,
            own_media: false,
            save_to_downloads: false,
        };
        let dl_img = synthetic_downloadable("image/jpeg", 0xab);
        let mut incoming_pending = ChatMessage::new_incoming(
            "auto-img".into(),
            "peer@example.invalid".into(),
            String::new(),
        );
        incoming_pending.media = Some(
            velo_core::MediaContent::image(Arc::new(vec![1, 2, 3]), "image/jpeg".into(), true)
                .with_download(Some(dl_img)),
        );
        let mut own_pending = ChatMessage::new_outgoing("own-img".into(), String::new());
        own_pending.media = incoming_pending.media.clone();
        let mut own_video = ChatMessage::new_outgoing("own-video".into(), String::new());
        own_video.media = Some(
            velo_core::MediaContent::video(Arc::new(Vec::new()), Some(2))
                .with_download(Some(synthetic_downloadable("video/mp4", 0xcd))),
        );
        let mut revoked_pending = incoming_pending.clone();
        revoked_pending.id = "revoked-img".into();
        revoked_pending.revoked = true;

        app.update(cx, |app, cx| {
            app.chats
                .push(Arc::new(Chat::new("peer@example.invalid".into())));
            assert!(app.needs_auto_download(
                "peer@example.invalid",
                &incoming_pending,
                incoming_pending.media.as_ref().unwrap(),
                auto,
            ));
            assert!(!app.needs_auto_download(
                "peer@example.invalid",
                &incoming_pending,
                incoming_pending.media.as_ref().unwrap(),
                crate::labs::AutoDownload::default(),
            ));
            assert!(!app.needs_auto_download(
                "other@example.invalid",
                &incoming_pending,
                incoming_pending.media.as_ref().unwrap(),
                auto,
            ));

            let mut status_chat = Chat::new(velo_core::STATUS_BROADCAST_JID.into());
            status_chat.messages.push(incoming_pending.clone());
            app.chats.push(Arc::new(status_chat));
            app.maybe_auto_download_with(
                velo_core::STATUS_BROADCAST_JID.into(),
                incoming_pending.id.clone(),
                false,
                auto,
                cx,
            );
            assert!(app.auto_download_attempts.is_empty());

            app.find_chat_mut("peer@example.invalid")
                .unwrap()
                .messages
                .extend([
                    own_pending.clone(),
                    own_video.clone(),
                    revoked_pending.clone(),
                ]);
            for (message, id) in [(&own_pending, "own-img"), (&own_video, "own-video")] {
                assert!(!app.needs_auto_download(
                    "peer@example.invalid",
                    message,
                    message.media.as_ref().unwrap(),
                    auto,
                ));
                app.maybe_auto_download_with(
                    "peer@example.invalid".into(),
                    id.into(),
                    false,
                    auto,
                    cx,
                );
                assert!(!app.is_downloading(id));
            }
            app.maybe_auto_download_with(
                "peer@example.invalid".into(),
                revoked_pending.id.clone(),
                false,
                auto,
                cx,
            );
            assert!(app.auto_download_attempts.is_empty());

            let own = crate::labs::AutoDownload {
                own_media: true,
                ..auto
            };
            app.maybe_auto_download_with(
                "peer@example.invalid".into(),
                revoked_pending.id.clone(),
                false,
                own,
                cx,
            );
            assert!(app.auto_download_attempts.is_empty());
            for (message, id) in [(&own_pending, "own-img"), (&own_video, "own-video")] {
                assert!(app.needs_auto_download(
                    "peer@example.invalid",
                    message,
                    message.media.as_ref().unwrap(),
                    own,
                ));
                app.maybe_auto_download_with(
                    "peer@example.invalid".into(),
                    id.into(),
                    false,
                    own,
                    cx,
                );
                assert!(app.is_downloading(id));
                assert!(
                    app.auto_download_attempts
                        .contains(&("peer@example.invalid".to_string(), id.to_string(),))
                );
            }
            assert!(app.document_transfers.rows.is_empty());
        });

        let _ = std::fs::remove_file(path);
    }

    /// Saved files are forgotten on restart, so a document drawn again must
    /// not be written to Downloads again; only one that just arrived is.
    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn auto_download_writes_files_only_for_messages_that_just_arrived(
        cx: &mut gpui::TestAppContext,
    ) {
        let path =
            std::env::temp_dir().join(format!("velo-auto-save-test-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let endpoint = velo_ipc::Endpoint::connect_at(&path).unwrap();
        let (_peer, _) = listener.accept().unwrap();

        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let app = cx.update(|cx| cx.new(WhatsAppApp::new));
        let jid = "peer@example.invalid";
        app.update(cx, |app, cx| {
            app.client = Some(crate::session::Session::recording_test_session(endpoint));
            app.app_state = AppState::Connected;
            app.visible_chat = Some(jid.into());
            app.selected_chat = Some(jid.into());
            let mut chat = Chat::new(jid.into());
            for (id, hash) in [
                ("scrolled", 1),
                ("arrived", 2),
                ("arrived-unsaved", 3),
                ("burst", 4),
            ] {
                let mut message = ChatMessage::new_incoming(id.into(), jid.into(), String::new());
                message.media = Some(
                    velo_core::MediaContent::document(
                        "application/pdf".into(),
                        Some("report.pdf".into()),
                    )
                    .with_download(Some(synthetic_downloadable("application/pdf", hash))),
                );
                chat.messages.push(message);
            }
            app.chats.push(Arc::new(chat));

            let auto = crate::labs::AutoDownload {
                documents: true,
                save_to_downloads: true,
                ..Default::default()
            };
            app.maybe_auto_download_with(jid.into(), "scrolled".into(), true, auto, cx);
            assert!(app.is_downloading("scrolled"));
            assert!(app.document_transfers.rows.is_empty());

            let destination = |app: &WhatsAppApp, id: &str| {
                let scope = document_scope_key(&app.account_scope(), jid, id);
                app.document_transfers.rows[&app.document_transfers.key(&scope)].destination
            };
            app.maybe_auto_download_with(jid.into(), "arrived".into(), false, auto, cx);
            assert_eq!(
                destination(app, "arrived"),
                DestinationForFile::QuietDownloads
            );

            let unsaved = crate::labs::AutoDownload {
                save_to_downloads: false,
                ..auto
            };
            app.maybe_auto_download_with(jid.into(), "arrived-unsaved".into(), false, unsaved, cx);
            assert_eq!(
                destination(app, "arrived-unsaved"),
                DestinationForFile::QuietCache
            );

            // Three are running, so a fourth waits, and drawing its row does
            // not take the turn that will save it.
            app.maybe_auto_download_with(jid.into(), "burst".into(), false, auto, cx);
            assert_eq!(app.auto_download_waiting.len(), 1);
            let burst = app.find_chat(jid).unwrap().messages[3].clone();
            assert!(!app.needs_auto_download(jid, &burst, burst.media.as_ref().unwrap(), auto));
            app.pump_auto_downloads_with(auto, cx);
            assert_eq!(app.auto_download_waiting.len(), 1);
            app.finish_download("scrolled");
            app.pump_auto_downloads_with(auto, cx);
            assert!(app.auto_download_waiting.is_empty());
            assert_eq!(
                destination(app, "burst"),
                DestinationForFile::QuietDownloads
            );
        });

        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn video_cache_key_falls_back_to_download_hash_without_overwriting_poster(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let app = cx.update(|cx| cx.new(WhatsAppApp::new));
        app.update(cx, |app, _cx| {
            let mut chat = Chat::new("peer@example.invalid".into());
            let mut video = ChatMessage::new_incoming(
                "vid-1".into(),
                "peer@example.invalid".into(),
                String::new(),
            );
            video.media = Some(
                velo_core::MediaContent::video(Arc::new(vec![0xff, 0xd8, 0xff]), None)
                    .with_download(Some(synthetic_downloadable("video/mp4", 0x2a))),
            );
            chat.messages.push(video);
            app.chats.push(Arc::new(chat));
            app.selected_chat = Some("peer@example.invalid".into());

            let media = app.find_chat("peer@example.invalid").unwrap().messages[0]
                .media
                .as_ref()
                .unwrap();
            assert!(media.data_is_preview);
            assert_eq!(
                app.video_cache_key("vid-1").as_deref(),
                Some("d-2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a")
            );
        });
    }
}

#[cfg(test)]
mod document_scope_tests {
    use super::{
        DestinationForFile, DocumentTransfers, FilePhase, document_scope_key, handoff_if_current,
    };

    #[test]
    fn paused_attempt_cannot_save_or_finish_after_resume() {
        let key = document_scope_key("account", "chat", "test");
        let mut transfers = DocumentTransfers::default();
        let (old, mut cancelled) = transfers
            .begin(&key, DestinationForFile::Downloads)
            .unwrap();
        transfers.pause(&key, old);
        assert_eq!(cancelled.try_recv(), Ok(()));
        assert!(!transfers.saving(&key, old));
        assert!(!transfers.finish(&key, old, true));
        let intent = transfers.dismiss(&key, old).unwrap();
        assert_eq!(intent, DestinationForFile::Downloads);
        let (new, _) = transfers.begin(&key, intent).unwrap();
        transfers.pause(&key, old);
        assert!(!transfers.finish(&key, old, false));
        assert!(transfers.saving(&key, new));
        transfers.pause(&key, new);
        assert!(transfers.finish(&key, new, false));
    }

    #[test]
    fn a_failure_never_arms_the_next_download() {
        let scope = document_scope_key("account", "chat", "test");
        for intent in [
            DestinationForFile::SaveAs,
            DestinationForFile::PreviewPdf,
            DestinationForFile::Downloads,
            DestinationForFile::Clipboard,
        ] {
            let mut transfers = DocumentTransfers::default();
            let (old, _) = transfers.begin(&scope, intent).unwrap();
            assert!(transfers.begin(&scope, DestinationForFile::Cache).is_none());
            assert!(transfers.finish(&scope, old, true));
            assert_eq!(transfers.rows[&scope].phase, FilePhase::Failed);
            let (new, _) = transfers.begin(&scope, DestinationForFile::Cache).unwrap();
            assert_ne!(new, old);
            assert_eq!(
                transfers.rows[&scope].destination,
                DestinationForFile::Cache
            );
            assert!(!transfers.saving(&scope, old));
            assert!(!transfers.finish(&scope, old, true));
            assert!(transfers.saving(&scope, new));
            assert!(transfers.finish(&scope, new, false));
            assert!(transfers.rows.is_empty());
        }
    }

    #[test]
    fn only_explicit_retry_restores_the_failed_action() {
        let scope = document_scope_key("account", "chat", "test");
        let mut transfers = DocumentTransfers::default();
        let (id, _) = transfers.begin(&scope, DestinationForFile::SaveAs).unwrap();
        assert!(transfers.saving(&scope, id));
        assert!(transfers.finish(&scope, id, true));
        assert_eq!(
            transfers.dismiss(&scope, id),
            Some(DestinationForFile::SaveAs)
        );
        assert_eq!(transfers.dismiss(&scope, id), None);
    }

    #[test]
    fn download_cancel_cannot_interrupt_a_committed_write_or_a_sibling() {
        let a = document_scope_key("|", "first", "file");
        let b = document_scope_key("account", "second", "file");
        let hydrated = document_scope_key("account", "first", "file");
        let mut transfers = DocumentTransfers::default();
        let (first, mut cancel) = transfers.begin(&a, DestinationForFile::Downloads).unwrap();
        assert_eq!(transfers.key(&hydrated), a);
        assert!(
            transfers
                .begin(&hydrated, DestinationForFile::Cache)
                .is_none()
        );
        let (second, _) = transfers.begin(&b, DestinationForFile::Downloads).unwrap();
        transfers.dismiss(&a, first);
        assert_eq!(cancel.try_recv(), Ok(()));
        assert!(!transfers.saving(&a, first));
        assert!(transfers.saving(&b, second));
        transfers.dismiss(&b, second);
        assert_eq!(transfers.rows[&b].phase, FilePhase::Saving);
        transfers.clear();
        let (fresh, _) = transfers.begin(&b, DestinationForFile::Cache).unwrap();
        assert_ne!(fresh, second);
        assert!(!transfers.finish(&b, second, false));
    }

    #[test]
    fn regression_193_same_message_id_isolated_by_account_and_chat() {
        let first = document_scope_key("account-a", "chat-a", "message-1");
        assert_ne!(
            first,
            document_scope_key("account-b", "chat-a", "message-1")
        );
        assert_ne!(
            first,
            document_scope_key("account-a", "chat-b", "message-1")
        );
        assert_eq!(
            first,
            document_scope_key("account-a", "chat-a", "message-1")
        );
    }

    #[test]
    fn regression_193_delayed_old_account_download_is_not_handed_off_or_recorded() {
        futures_lite::future::block_on(async {
            let expected_generation = 4_u64;
            let expected_account = "account-a";
            let scope = document_scope_key(expected_account, "chat-a", "message-1");
            let current_generation = std::future::poll_fn(|_| {
                std::task::Poll::Ready(expected_generation.wrapping_add(1))
            })
            .await;
            let current_account = expected_account;
            let mut handed_off = false;
            let mut saved_documents = std::collections::HashMap::new();

            // The delayed completion crosses an async boundary after logout
            // invalidates the generation; identity remains unchanged.
            let completion = handoff_if_current(
                current_generation,
                current_account,
                expected_generation,
                expected_account,
                async {
                    handed_off = true;
                    std::path::PathBuf::from("old-session.pdf")
                },
            )
            .await;
            if let Some(path) = completion {
                saved_documents.insert(scope.clone(), path);
            }

            assert!(!handed_off);
            assert!(!saved_documents.contains_key(&scope));
            // Account switching without a generation change must also fail.
            let switched_account = handoff_if_current(4, "account-b", 4, "account-a", async {
                panic!("stale account must not reach platform handoff");
            })
            .await;
            assert!(switched_account.is_none());

            // The daemon can publish Connected before account metadata. Let
            // that same session's initial identity hydrate without dropping
            // its download; saved paths are keyed under the current identity.
            let hydrated_account = handoff_if_current(4, "account-a", 4, "|", async {
                std::path::PathBuf::from("hydrated-session.pdf")
            })
            .await;
            assert_eq!(
                hydrated_account,
                Some(std::path::PathBuf::from("hydrated-session.pdf"))
            );
        });
    }

    #[test]
    fn regression_193_current_session_download_is_handed_off_and_recorded() {
        futures_lite::future::block_on(async {
            let scope = document_scope_key("account-a", "chat-a", "message-1");
            let mut handed_off = false;
            let mut saved_documents = std::collections::HashMap::new();
            let completion = handoff_if_current(4, "account-a", 4, "account-a", async {
                handed_off = true;
                std::path::PathBuf::from("document.pdf")
            })
            .await;
            if let Some(path) = completion {
                saved_documents.insert(scope.clone(), path);
            }

            assert!(handed_off);
            assert_eq!(
                saved_documents.get(&scope),
                Some(&std::path::PathBuf::from("document.pdf"))
            );
        });
    }
}

/// One picture in the Media hub: a photo, video or sticker from any chat.
pub(crate) struct HubTile {
    pub chat_jid: String,
    pub chat_name: String,
    pub message_id: String,
    pub source: Option<gpui::ImageSource>,
    /// Where the small preview of a photo not yet downloaded is kept.
    pub preview_key: Option<String>,
    pub video: bool,

    pub at: chrono::DateTime<chrono::Utc>,
}

/// The heading a picture from `at` is filed under, seen from `now`.
pub(crate) fn date_group(
    at: chrono::DateTime<chrono::Utc>,
    now: chrono::DateTime<chrono::Utc>,
) -> String {
    use chrono::Datelike as _;
    let local = at.with_timezone(&chrono::Local).date_naive();
    let today = now.with_timezone(&chrono::Local).date_naive();
    let days = (today - local).num_days();
    if days <= 0 {
        crate::tr!(Today).into()
    } else if days == 1 {
        crate::tr!(Yesterday).into()
    } else if days < 7 {
        crate::tr!(ThisWeek).into()
    } else if local.year() == today.year() && local.month() == today.month() {
        crate::tr!(ThisMonth).into()
    } else {
        crate::utils::month_year(local)
    }
}

impl WhatsAppApp {
    /// The newest photos, videos and stickers across every chat, for the
    /// Media hub, filtered by chat name. Only what is loaded and here is
    /// drawn; a picture not yet downloaded shows as a tile to open.
    pub(crate) fn media_hub(
        &self,
        query: &str,
        kind: Option<&MediaType>,
        page: usize,
        per_page: usize,
        cx: &App,
    ) -> (Vec<HubTile>, usize) {
        let query = query.trim().to_lowercase();
        let labs = crate::labs::current();
        let mut found: Vec<(
            &chrono::DateTime<chrono::Utc>,
            &Chat,
            &velo_core::ChatMessage,
        )> = self
            .chats
            .iter()
            // Status updates are not a chat's media, and would bury it.
            .filter(|chat| chat.jid != "status@broadcast" && !labs.is_hidden(&chat.jid))
            .flat_map(|chat| {
                let q = query.as_str();
                let all = q.is_empty() || chat.name.to_lowercase().contains(q);
                chat.messages
                    .iter()
                    .filter(move |m| {
                        !m.revoked
                            && !crate::labs::hidden_by_delete(m)
                            && m.media.as_ref().is_some_and(|media| {
                                matches!(
                                    media.media_type,
                                    MediaType::Image | MediaType::Video | MediaType::Sticker
                                ) && kind.is_none_or(|k| *k == media.media_type)
                                    && (all
                                        || media
                                            .caption
                                            .as_ref()
                                            .is_some_and(|v| v.to_lowercase().contains(q))
                                        || media
                                            .file_name
                                            .as_ref()
                                            .is_some_and(|v| v.to_lowercase().contains(q)))
                            })
                    })
                    .map(move |m| (&m.timestamp, chat.as_ref(), m))
            })
            .collect();
        // Partition first to avoid sorting thousands of off-page attachments.
        let newest = |a: &(
            &chrono::DateTime<chrono::Utc>,
            &Chat,
            &velo_core::ChatMessage,
        ),
                      b: &(
            &chrono::DateTime<chrono::Utc>,
            &Chat,
            &velo_core::ChatMessage,
        )| {
            b.0.cmp(a.0)
                .then_with(|| a.1.jid.cmp(&b.1.jid))
                .then_with(|| a.2.id.cmp(&b.2.id))
        };
        let total = found.len();
        let start = page.saturating_mul(per_page);
        let limit = start.saturating_add(per_page);
        if found.len() > limit {
            found.select_nth_unstable_by(limit, newest);
            found.truncate(limit);
        }
        if start > 0 && start < found.len() {
            found.select_nth_unstable_by(start, newest);
        }
        let mut page = found.into_iter().skip(start).collect::<Vec<_>>();
        page.sort_unstable_by(newest);
        let tiles = page
            .into_iter()
            .map(|(_, chat, message)| {
                let media = message.media.as_ref();
                let source = media
                    .filter(|media| {
                        !media.data.is_empty()
                            && (media.media_type != MediaType::Video || media.data_is_preview)
                    })
                    .and_then(|media| self.get_decoded_image(&message.id, media, cx))
                    .map(|image| {
                        if media.is_some_and(|m| m.data_is_preview) {
                            image.preview_source(true)
                        } else {
                            image.tile_source(true)
                        }
                    });
                HubTile {
                    chat_jid: chat.jid.clone(),
                    chat_name: crate::app::chat_row::display_name(
                        &chat.name,
                        self.is_own_number(&chat.jid),
                    ),
                    message_id: message.id.clone(),
                    source,
                    preview_key: media.and_then(|m| m.preview_cache_key.clone()),
                    video: media.is_some_and(|m| m.media_type == velo_core::MediaType::Video),

                    at: message.timestamp,
                }
            })
            .collect();
        (tiles, total)
    }
}

#[cfg(test)]
mod hub_date_tests {
    #[test]
    fn pictures_are_filed_under_the_right_heading() {
        let now = velo_core::clock::now_utc();
        let day = chrono::TimeDelta::days(1);
        assert_eq!(super::date_group(now, now), "Today");
        assert_eq!(super::date_group(now - day, now), "Yesterday");
        assert_eq!(super::date_group(now - day * 3, now), "This week");
        let old = super::date_group(now - day * 400, now);
        assert!(old.chars().any(|c| c.is_ascii_digit()), "{old}");
    }
}
