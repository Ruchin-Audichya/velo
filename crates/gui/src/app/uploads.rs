//! The window owns pending choices only. The daemon owns the upload and
//! decides whether a cancellation beat the commit boundary.
use super::*;
use crate::components::photo_edit::{PhotoEdit, PhotoQuality};
use crate::platform::picker::Picked;
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants},
};
use velo_core::UploadPhase;

const PARALLEL: usize = 3;
const MAX_ROWS: usize = 128;
const MAX_BYTES: u64 = 2 * velo_ipc::MAX_STAGED_BYTES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Queued,
    Preparing,
    Staging,
    Uploading,
    Cancelling,
    Sending,
    Failed,
    Uncertain,
}

impl State {
    fn active(self) -> bool {
        !matches!(self, Self::Queued | Self::Failed | Self::Uncertain)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Queued => crate::tr!(UploadQueued),
            Self::Preparing => crate::tr!(UploadPreparing),
            Self::Staging => crate::tr!(UploadStaging),
            Self::Uploading => crate::tr!(UploadActive),
            Self::Cancelling => crate::tr!(UploadCancelling),
            Self::Sending => crate::tr!(UploadSending),
            Self::Failed => crate::tr!(UploadFailed),
            Self::Uncertain => crate::tr!(UploadUnknown),
        }
    }
}

pub(super) struct Attempt {
    jid: String,
    local: String,
    message: String,
    file: Arc<Picked>,
    caption: Option<String>,
    quote: Option<QuotedMessage>,
    edit: PhotoEdit,
    quality: PhotoQuality,
    prepared: Option<Picked>,
    state: State,
    failure: Option<State>,
    body: Option<crate::session::ByteSender>,
    staging: Option<Entity<super::transfer_meter::Meter>>,
}

impl Attempt {
    fn echo(&self) -> ChatMessage {
        let mut message = ChatMessage::new_outgoing_with_media(
            self.local.clone(),
            self.caption.clone().unwrap_or_default(),
            match self.file.kind {
                velo_core::OutgoingMedia::Image => velo_core::MediaContent::image(
                    Arc::default(),
                    self.file.mime_type.clone(),
                    false,
                ),
                velo_core::OutgoingMedia::Sticker => velo_core::MediaContent::sticker(
                    Arc::default(),
                    self.file.mime_type.clone(),
                    false,
                    false,
                ),
                kind => super::attaching::echo_of(&self.file, kind),
            },
        );
        message.quoted = self.quote.clone();
        message
    }
}

#[derive(Default)]
pub(super) struct Queue(Vec<Attempt>);

impl Queue {
    pub(super) fn room(&self, files: &[crate::components::PreviewFile]) -> bool {
        self.0.len() + files.len() <= MAX_ROWS
            && self
                .0
                .iter()
                .map(|a| a.file.bytes.len() as u64)
                .chain(files.iter().map(|f| f.file.bytes.len() as u64))
                .sum::<u64>()
                <= MAX_BYTES
    }

    fn ready(&mut self) -> Option<(usize, Picked)> {
        let (index, a) = self
            .0
            .iter_mut()
            .enumerate()
            .find(|(_, a)| a.state == State::Preparing)?;
        Some((index, a.prepared.take()?))
    }

    fn next(&mut self) -> Option<&mut Attempt> {
        if self.0.iter().filter(|a| a.state.active()).count() >= PARALLEL {
            return None;
        }
        let a = self.0.iter_mut().find(|a| a.state == State::Queued)?;
        a.state = State::Preparing;
        Some(a)
    }

    pub(super) fn assigned(&mut self, jid: &str, local: &str, message: &str) {
        if let Some(a) = self
            .0
            .iter_mut()
            .find(|a| a.jid == jid && a.local == local && a.state != State::Failed)
        {
            a.message = message.to_owned();
            a.state = State::Sending;
        }
    }

    fn fail(&mut self, jid: &str, message: &str) -> bool {
        let Some(a) = self
            .0
            .iter_mut()
            .find(|a| a.jid == jid && a.message == message)
        else {
            return false;
        };
        a.failure = Some(a.state);
        a.state = State::Failed;
        true
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.0.iter().position(|a| a.local == id)
    }

    pub(super) fn interrupted(&mut self) {
        for a in &mut self.0 {
            a.prepared = None;
            a.state = match a.state {
                State::Queued | State::Preparing | State::Failed => State::Failed,
                _ => State::Uncertain,
            };
        }
    }
}

impl WhatsAppApp {
    pub(super) fn queue_files(
        &mut self,
        preview: PendingPastePreview,
        caption: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let mut quote = self.take_reply_draft(preview.reply, cx);
        let mut caption = caption;
        let jid = preview.jid;
        let mut drawn = false;
        for file in preview.files {
            let local = Self::next_local_id("local_media");
            let attempt = Attempt {
                jid: jid.clone(),
                message: local.clone(),
                local,
                file: file.file,
                caption: caption.take(),
                quote: quote.take(),
                edit: preview.photo_edit,
                quality: preview.photo_quality,
                prepared: None,
                state: State::Queued,
                failure: None,
                body: None,
                staging: None,
            };
            #[cfg(test)]
            self.attachment_attempts
                .push(((*attempt.file).clone(), attempt.caption.clone()));
            drawn |= self.add_message_to_chat(&jid, attempt.echo(), cx);
            self.uploads.0.push(attempt);
        }
        if drawn && preview.chat_was_visible && self.selected_chat.as_deref() == Some(&jid) {
            self.scroll_to_last_message();
        }
        self.pump_uploads(cx);
    }

    fn pump_uploads(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if !self.can_send() {
            return;
        }
        // A later decode can finish first. Reserve staging tickets in
        // selection order, then let network sends complete independently.
        while let Some((index, file)) = self.uploads.ready() {
            let a = &mut self.uploads.0[index];
            let Some(client) = &self.client else {
                a.state = State::Failed;
                continue;
            };
            a.state = State::Staging;
            let (meter, progress) = super::transfer_meter::Meter::subscribe(file.size(), cx);
            a.staging = Some(meter);
            client.send_media_message(
                &a.jid,
                crate::session::Attachment {
                    document: file.document,
                    bytes: file.bytes,
                    kind: file.kind,
                    mime_type: file.mime_type,
                    file_name: file.file_name,
                    caption: a.caption.clone(),
                },
                a.local.clone(),
                a.quote.clone(),
                Some(progress),
            );
        }
        while let Some(a) = self.uploads.next() {
            let id = a.local.clone();
            let source = a.file.clone();
            let (edit, quality) = (a.edit, a.quality);
            let task = cx.background_executor().spawn(async move {
                // Keep a bounded retry source. Copy and transcode away from the UI.
                let mut file = (*source).clone();
                if file.kind == velo_core::OutgoingMedia::Image {
                    match crate::components::photo_edit::prepare(&file.bytes, edit, quality) {
                        Ok(Some(bytes)) => {
                            file.bytes = bytes;
                            file.mime_type = "image/jpeg".into();
                            file.file_name = super::attaching::jpeg_name(&file.file_name);
                        }
                        Ok(None) => {}
                        // Never send an unedited original if a requested crop failed.
                        Err(_) if !edit.is_identity() => return None,
                        Err(error) => warn!("photo preparation failed: {error}"),
                    }
                }
                let media = matches!(
                    file.kind,
                    velo_core::OutgoingMedia::Image | velo_core::OutgoingMedia::Sticker
                )
                .then(|| super::attaching::echo_of(&file, file.kind));
                Some((file, media))
            });
            cx.spawn(async move |entity: WeakEntity<Self>, cx| {
                let file = task.await;
                let _ = entity.update(cx, |app, cx| {
                    let Some(index) = app.uploads.index(&id) else {
                        return;
                    };
                    let a = &mut app.uploads.0[index];
                    if a.state != State::Preparing {
                        return;
                    }
                    if let Some((file, media)) = file {
                        a.prepared = Some(file);
                        let jid = a.jid.clone();
                        if let Some(media) = media
                            && let Some(chat) = app.find_chat_mut(&jid)
                            && let Some(message) = chat.messages.iter_mut().find(|m| m.id == id)
                        {
                            message.media = Some(media);
                            app.invalidate_message_cache(&jid, cx);
                        }
                    } else {
                        a.failure = Some(State::Preparing);
                        a.state = State::Failed;
                    }
                    app.pump_uploads(cx);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(super) fn upload_failed(&mut self, jid: &str, message: &str, cx: &mut Context<Self>) {
        if self.uploads.fail(jid, message) {
            self.pump_uploads(cx);
        }
    }

    pub(super) fn upload_changed(&mut self, id: &str, phase: UploadPhase, cx: &mut Context<Self>) {
        let Some(index) = self.uploads.index(id) else {
            return;
        };
        match phase {
            UploadPhase::Uploading => {
                let a = &mut self.uploads.0[index];
                if a.state == State::Staging {
                    a.staging = None;
                    a.state = State::Uploading;
                }
            }
            UploadPhase::Body {
                attempt,
                bytes,
                total,
            } => {
                let a = &mut self.uploads.0[index];
                if a.state == State::Uploading && total > 0 && bytes <= total {
                    let sender = a.body.get_or_insert_with(|| {
                        let (meter, tx) = super::transfer_meter::Meter::subscribe(total, cx);
                        a.staging = Some(meter);
                        tx
                    });
                    sender.send_replace((attempt, bytes));
                }
                return;
            }
            UploadPhase::Cancelled => self.discard_attempt(index, cx),
            UploadPhase::Submitted => {
                // Keep normal receipt ticks authoritative. A successful send
                // operation alone does not imply server acknowledgement.
                self.uploads.0.remove(index);
            }
        }
        self.pump_uploads(cx);
    }

    fn discard_attempt(&mut self, index: usize, cx: &mut Context<Self>) {
        let a = self.uploads.0.remove(index);
        if a.message == a.local
            && let Some(chat) = self.find_chat_mut(&a.jid)
        {
            chat.remove_message_for_me(&a.local);
            self.invalidate_message_cache(&a.jid, cx);
            self.invalidate_chat_cache();
        }
    }

    fn change_upload(&mut self, id: &str, retry: bool, cx: &mut Context<Self>) {
        let Some(index) = self.uploads.index(id) else {
            return;
        };
        let a = &self.uploads.0[index];
        if retry {
            if !self.can_send() || a.state != State::Failed {
                return;
            }
            let mut a = self.uploads.0.remove(index);
            if a.local == a.message
                && let Some(chat) = self.find_chat_mut(&a.jid)
            {
                chat.remove_message_for_me(&a.local);
            }
            a.local = Self::next_local_id("local_media");
            a.message = a.local.clone();
            a.state = State::Queued;
            a.failure = None;
            a.staging = None;
            a.body = None;
            self.add_message_to_chat(&a.jid, a.echo(), cx);
            self.uploads.0.push(a);
        } else {
            match a.state {
                State::Staging | State::Uploading => {
                    if let Some(client) = &self.client {
                        client.cancel_upload(id.to_owned());
                        self.uploads.0[index].state = State::Cancelling;
                    }
                }
                State::Sending | State::Cancelling => return,
                _ => self.discard_attempt(index, cx),
            }
        }
        self.pump_uploads(cx);
    }

    pub(crate) fn upload_controls(
        &self,
        jid: &str,
        message: &str,
        entity: Entity<Self>,
        cx: &App,
    ) -> Option<gpui::AnyElement> {
        let attempt = self
            .uploads
            .0
            .iter()
            .find(|a| a.jid == jid && a.message == message)?;
        let state = attempt.state;
        let button = |label: &'static str, retry: bool| {
            let entity = entity.clone();
            let id = attempt.local.clone();
            Button::new(gpui::SharedString::from(format!("upload-{id}-{retry}")))
                .small()
                .ghost()
                .label(label)
                .accessibility_label(format!("{} {}", label, attempt.file.file_name))
                .tab_stop(true)
                .on_click(move |_, _, cx| {
                    entity.update(cx, |app, cx| app.change_upload(&id, retry, cx))
                })
        };
        let metrics = cx.product().metrics;
        Some(
            gpui::div()
                .flex()
                .items_center()
                .justify_end()
                .gap(metrics.space_sm())
                .pr(metrics.space_lg())
                .text_size(metrics.text_small())
                .text_color(cx.theme().foreground)
                .when(state.active(), |el| {
                    if matches!(state, State::Staging | State::Uploading)
                        && let Some(meter) = &attempt.staging
                    {
                        return el.child(meter.clone());
                    }
                    el.child(crate::components::parts::transfer_ring(
                        format!("ring-upload-{message}").into(),
                        cx,
                    ))
                })
                .flex_wrap()
                .when(state != State::Staging && attempt.body.is_none(), |el| {
                    el.child(crate::utils::format_size(attempt.file.size()))
                })
                .child(match (state, attempt.failure) {
                    (State::Failed, Some(State::Preparing)) => crate::tr!(UploadPrepareFailed),
                    (State::Failed, Some(State::Staging)) => crate::tr!(UploadStageFailed),
                    (State::Failed, Some(State::Uploading)) => crate::tr!(UploadNetworkFailed),
                    _ => state.label(),
                })
                .when(state == State::Failed, |el| {
                    el.child(button(crate::tr!(RetryNow), true))
                })
                .when(!matches!(state, State::Sending | State::Cancelling), |el| {
                    el.child(button(
                        if matches!(state, State::Failed | State::Uncertain) {
                            crate::tr!(Remove)
                        } else {
                            crate::tr!(Cancel)
                        },
                        false,
                    ))
                })
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn queue(count: usize) -> Queue {
        Queue(
            (0..count)
                .map(|i| Attempt {
                    jid: "chat".into(),
                    local: i.to_string(),
                    message: i.to_string(),
                    file: Arc::new(Picked::automatic(
                        "demo.txt".into(),
                        "text/plain".into(),
                        vec![0],
                    )),
                    caption: None,
                    quote: None,
                    edit: PhotoEdit::default(),
                    quality: PhotoQuality::default(),
                    prepared: None,
                    state: State::Queued,
                    failure: None,
                    body: None,
                    staging: None,
                })
                .collect(),
        )
    }

    #[gpui::test]
    fn body_progress_is_scoped_to_uploading_and_never_marks_sent(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = super::super::body::tests::connected_app_fixture(cx);
        cx.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.uploads = queue(1);
                app.uploads.0[0].state = State::Staging;
                let sample = UploadPhase::Body {
                    attempt: 1,
                    bytes: 100,
                    total: 100,
                };
                app.upload_changed("0", sample, cx);
                assert!(app.uploads.0[0].body.is_none());
                app.upload_changed("0", UploadPhase::Uploading, cx);
                app.upload_changed("0", sample, cx);
                let a = &app.uploads.0[0];
                assert_eq!(a.state, State::Uploading);
                assert_eq!(*a.body.as_ref().unwrap().borrow(), (1, 100));
                app.upload_changed("0", UploadPhase::Submitted, cx);
                app.upload_changed("0", sample, cx);
                assert!(app.uploads.0.is_empty());
            })
        });
    }

    #[gpui::test]
    fn retry_preserves_caption_and_rejects_old_callbacks(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = super::super::body::tests::connected_app_fixture(cx);
        cx.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.uploads = queue(1);
                let a = &mut app.uploads.0[0];
                a.jid = "peer@example.invalid".into();
                a.caption = Some("caption".into());
                a.state = State::Failed;
                app.change_upload("0", true, cx);
                let id = app.uploads.0[0].local.clone();
                assert_ne!(id, "0");
                app.upload_changed("0", UploadPhase::Submitted, cx);
                app.upload_changed("0", UploadPhase::Cancelled, cx);
                app.change_upload("0", true, cx);
                assert_eq!(app.uploads.0.len(), 1);
                assert_eq!(app.uploads.0[0].caption.as_deref(), Some("caption"));
                app.change_upload(&id, false, cx);
                assert!(app.uploads.0.is_empty());
            })
        });
        cx.run_until_parked();
        cx.read(|cx| assert!(app.read(cx).uploads.0.is_empty()));
    }

    #[test]
    fn preparation_finishes_out_of_order_but_staging_stays_ordered() {
        let mut q = queue(2);
        q.next().unwrap();
        q.next().unwrap();
        q.0[1].prepared = Some((*q.0[1].file).clone());
        assert!(q.ready().is_none());
        q.0[0].prepared = Some((*q.0[0].file).clone());
        assert_eq!(q.ready().unwrap().0, 0);
        q.0[0].state = State::Staging;
        assert_eq!(q.ready().unwrap().0, 1);
    }

    #[test]
    fn failed_upload_releases_its_slot_even_when_siblings_are_still_active() {
        for index in 0..PARALLEL {
            let mut q = queue(PARALLEL + 1);
            for i in 0..PARALLEL {
                assert_eq!(q.next().unwrap().local, i.to_string());
            }
            assert!(q.next().is_none());
            assert!(!q.fail("other", &index.to_string()));
            assert!(q.fail("chat", &index.to_string()));
            assert_eq!(q.next().unwrap().local, PARALLEL.to_string());
            assert!(q.next().is_none());
        }
    }

    #[test]
    fn late_acknowledgement_beats_a_cancel_and_failure_follows_the_assigned_id() {
        let mut q = queue(1);
        q.next().unwrap().state = State::Cancelling;
        q.assigned("chat", "0", "assigned");
        assert_eq!(q.0[0].state, State::Sending);
        assert!(!q.fail("chat", "0"));
        assert!(q.fail("chat", "assigned"));
        q.assigned("chat", "0", "stale");
        assert_eq!(q.0[0].state, State::Failed);
    }

    #[test]
    fn disconnect_never_requeues_a_possibly_delivered_file() {
        let mut q = queue(3);
        q.next().unwrap().state = State::Uploading;
        q.next().unwrap();
        q.interrupted();
        assert_eq!(q.0[0].state, State::Uncertain);
        assert_eq!(q.0[1].state, State::Failed);
        assert_eq!(q.0[2].state, State::Failed);
        assert!(q.next().is_none());
    }
}
