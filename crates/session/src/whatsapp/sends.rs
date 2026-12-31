//! Sends a scriptable front end asks for: text with quotes and mentions,
//! media and voice notes read from a filesystem path.
//!
//! The GUI stages payloads through the daemon's media cache because a frame
//! is capped at one megabyte; the CLI names a path the daemon can read
//! itself, so there is nothing to stage. What happens after the bytes exist
//! is the same upload-record-send as [`WhatsAppClient::send_media_message`],
//! and what comes back — rather than a bubble rename — is the id the server
//! assigned, which is what a script keys on.

use whatsapp_rust::wacore_binary::jid::Jid;
use whatsapp_rust::waproto::whatsapp as wa;

use super::WhatsAppClient;
use super::convert::quote_context;
use crate::exec::Task;

/// The server-assigned id and the send's timestamp, for a script to key on.
pub type SentReceipt = (String, i64);

impl WhatsAppClient {
    /// Send text, optionally as a reply and mentioning peers.
    ///
    /// The quote is resolved from the store rather than trusted from the
    /// caller: the wire carries a message id, and the sender, preview and
    /// kind behind it are facts this side holds. An unknown id is refused
    /// rather than sent as a hollow quote.
    ///
    /// `announce` exists for the one flow whose answer is the id *before* the
    /// send resolves: an enqueued send tells a client what to watch for, and
    /// the id it is told has to be the one the store records and WhatsApp is
    /// handed. It is sent after the outgoing record is admitted, then the send runs on.
    pub fn send_text_wire(
        &self,
        to: String,
        text: String,
        reply_to: Option<String>,
        mentions: Vec<String>,
        announce: Option<tokio::sync::oneshot::Sender<String>>,
    ) -> Task<Result<SentReceipt, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat: Jid = to.parse().map_err(|_| "not a chat address".to_string())?;
            if text.is_empty() {
                return Err("message text must not be empty".to_string());
            }
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };

            let quoted = match reply_to {
                Some(id) => Some(quoted_for_reply(&live.chat_store, &chat, &id).await?),
                None => None,
            };
            let mentioned: Vec<String> =
                mentions.into_iter().filter(|jid| !jid.is_empty()).collect();
            let message = if quoted.is_some() || !mentioned.is_empty() {
                let mut context = quoted.as_ref().map(quote_context).unwrap_or_default();
                if !mentioned.is_empty() {
                    context.mentioned_jid = mentioned;
                }
                {
                    let mut constructed: wa::Message = Default::default();
                    constructed.extended_text_message =
                        whatsapp_rust::waproto::protobuf::MessageField::some({
                            let mut constructed: wa::message::ExtendedTextMessage =
                                Default::default();
                            constructed.text = Some(text.clone());
                            constructed.context_info =
                                whatsapp_rust::waproto::protobuf::MessageField::some(context);
                            constructed
                        });
                    constructed
                }
            } else {
                {
                    let mut constructed: wa::Message = Default::default();
                    constructed.conversation = Some(text.clone());
                    constructed
                }
            };

            let client = &live.client;
            let msg_id = client.generate_message_id();
            admit_announced_outgoing(
                &live.chat_store,
                &chat,
                msg_id.as_str(),
                &message,
                &live.resolve_chat_names,
                announce,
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

    /// Send a contact card: a name and a WhatsApp number, as a vCard.
    pub fn send_contact(
        &self,
        to: String,
        name: String,
        number: String,
    ) -> Task<Result<SentReceipt, String>> {
        let session = self.session.clone();
        let reload = self.reload.clone();
        self.exec.spawn(async move {
            let chat: Jid = to.parse().map_err(|_| "not a chat address".to_string())?;
            let digits: String = number.chars().filter(char::is_ascii_digit).collect();
            if digits.len() < 6 {
                return Err("that is not a phone number".to_string());
            }
            let name = name.trim();
            let name = if name.is_empty() {
                digits.as_str()
            } else {
                name
            };
            let message = {
                let mut constructed: wa::Message = Default::default();
                constructed.contact_message =
                    whatsapp_rust::waproto::protobuf::MessageField::some({
                        let mut card: wa::message::ContactMessage = Default::default();
                        card.display_name = Some(name.to_string());
                        card.vcard = Some(contact_vcard(name, &digits));
                        card
                    });
                constructed
            };
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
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
            reload.notify_one();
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

    /// Send a poll: a question and its options, single or multiple choice.
    ///
    /// The library builds, encrypts and sends the creation with its secret;
    /// the row is written afterwards from what was sent, so the bubble votes
    /// exactly as one received from another device would.
    pub fn send_poll(
        &self,
        to: String,
        question: String,
        options: Vec<String>,
        multiple: bool,
    ) -> Task<Result<SentReceipt, String>> {
        let session = self.session.clone();
        let reload = self.reload.clone();
        self.exec.spawn(async move {
            let chat: Jid = to.parse().map_err(|_| "not a chat address".to_string())?;
            let question = question.trim().to_string();
            let options: Vec<String> = options
                .into_iter()
                .map(|option| option.trim().to_string())
                .filter(|option| !option.is_empty())
                .collect();
            if question.is_empty() {
                return Err("a poll needs a question".to_string());
            }
            if options.len() < 2 {
                return Err("a poll needs at least two options".to_string());
            }
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let selectable = selectable_answers(options.len(), multiple);
            let created = live
                .client
                .polls()
                .create(&chat, &question, &options, selectable)
                .await
                .map_err(|error| error.to_string())?;
            let sent = created.send_result();
            let message_id = sent.message_id.as_str().to_string();
            super::record_outgoing(
                &live.chat_store,
                &chat,
                &message_id,
                &sent.message,
                &live.resolve_chat_names,
            )?;
            // Windows learn of a row written outside their own send by the
            // reload every window already follows.
            reload.notify_one();
            Ok((message_id, whatsapp_rust::wacore::time::now_millis()))
        })
    }

    /// Send a file read from a daemon-local path.
    ///
    /// The kind comes from the mime — images and video inline, everything
    /// else as a document unless forced — because the wire carries a path,
    /// not a picker choice.
    pub fn send_media_from_path(
        &self,
        to: String,
        file_path: String,
        caption: Option<String>,
        mime_type: Option<String>,
        as_document: bool,
    ) -> Task<Result<SentReceipt, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat: Jid = to.parse().map_err(|_| "not a chat address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let path = std::path::PathBuf::from(&file_path);
            let data = crate::exec::unblock(move || std::fs::read(&path))
                .await
                .map_err(|e| format!("the send could not start: {e}"))?
                .map_err(|e| format!("could not read {file_path}: {e}"))?;
            if data.is_empty() {
                return Err(format!("{file_path} is empty"));
            }
            let file_name = file_path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(&file_path)
                .to_string();
            let mime = mime_type.unwrap_or_else(|| guess_mime(&file_name));
            let kind = if as_document {
                velo_core::OutgoingMedia::Document
            } else {
                velo_core::OutgoingMedia::for_mime(&mime)
            };
            let file = super::OutgoingFile {
                data,
                kind,
                mime_type: mime,
                file_name,
                caption,
                mentions: Default::default(),
            };

            let (shape, mut file) =
                match crate::exec::unblock(move || super::outgoing::prepare_for_send(file)).await {
                    Ok(Ok(prepared)) => prepared,
                    Ok(Err(reason)) => return Err(reason),
                    Err(e) => return Err(format!("that file could not be prepared: {e}")),
                };
            let data = std::mem::take(&mut file.data);
            let client = &live.client;
            let (media_type, options) = file.upload_options();
            let uploaded = match client.upload(data, media_type, options).await {
                Ok(response) => super::outgoing::Uploaded::from(response),
                Err(e) => return Err(e.to_string()),
            };
            let message = super::outgoing::message(&file, shape, uploaded, None);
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

    /// Send a voice note read from a daemon-local path.
    ///
    /// Duration and waveform are not derived: reading them means decoding
    /// the file, and a zeroed header sends where a refused one does not.
    pub fn send_audio_from_path(
        &self,
        to: String,
        file_path: String,
        ptt: bool,
    ) -> Task<Result<SentReceipt, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat: Jid = to.parse().map_err(|_| "not a chat address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let path = std::path::PathBuf::from(&file_path);
            let data = crate::exec::unblock(move || std::fs::read(&path))
                .await
                .map_err(|e| format!("the send could not start: {e}"))?
                .map_err(|e| format!("could not read {file_path}: {e}"))?;
            if data.is_empty() {
                return Err(format!("{file_path} is empty"));
            }
            let client = &live.client;
            let upload = match client
                .upload(
                    data,
                    whatsapp_rust::wacore::download::MediaType::Audio,
                    Default::default(),
                )
                .await
            {
                Ok(response) => response,
                Err(e) => return Err(e.to_string()),
            };
            let message = {
                let mut constructed: wa::Message = Default::default();
                constructed.audio_message = whatsapp_rust::waproto::protobuf::MessageField::some({
                    let mut constructed: wa::message::AudioMessage = Default::default();
                    constructed.url = Some(upload.url);
                    constructed.direct_path = Some(upload.direct_path);
                    constructed.media_key = Some(upload.media_key.to_vec());
                    constructed.file_sha256 = Some(upload.file_sha256.to_vec());
                    constructed.file_enc_sha256 = Some(upload.file_enc_sha256.to_vec());
                    constructed.file_length = Some(upload.file_length);
                    constructed.mimetype = Some("audio/ogg; codecs=opus".to_string());
                    constructed.seconds = Some(0);
                    constructed.ptt = Some(ptt);
                    constructed
                });
                constructed
            };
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

    /// Send a WebP sticker read from a daemon-local path.
    pub fn send_sticker_from_path(
        &self,
        to: String,
        file_path: String,
    ) -> Task<Result<SentReceipt, String>> {
        let session = self.session.clone();
        self.exec.spawn(async move {
            let chat: Jid = to.parse().map_err(|_| "not a chat address".to_string())?;
            let Some(live) = session.lock().await.clone() else {
                return Err("no session yet".to_string());
            };
            let path = std::path::PathBuf::from(&file_path);
            let data = crate::exec::unblock(move || std::fs::read(&path))
                .await
                .map_err(|e| format!("the send could not start: {e}"))?
                .map_err(|e| format!("could not read {file_path}: {e}"))?;
            if data.is_empty() {
                return Err(format!("{file_path} is empty"));
            }
            let client = &live.client;
            let upload = match client
                .upload(
                    data,
                    whatsapp_rust::wacore::download::MediaType::Sticker,
                    Default::default(),
                )
                .await
            {
                Ok(response) => response,
                Err(e) => return Err(e.to_string()),
            };
            let message = {
                let mut constructed: wa::Message = Default::default();
                constructed.sticker_message =
                    whatsapp_rust::waproto::protobuf::MessageField::some({
                        let mut constructed: wa::message::StickerMessage = Default::default();
                        constructed.url = Some(upload.url);
                        constructed.direct_path = Some(upload.direct_path);
                        constructed.media_key = Some(upload.media_key.to_vec());
                        constructed.file_sha256 = Some(upload.file_sha256.to_vec());
                        constructed.file_enc_sha256 = Some(upload.file_enc_sha256.to_vec());
                        constructed.file_length = Some(upload.file_length);
                        constructed.mimetype = Some("image/webp".to_string());
                        constructed
                    });
                constructed
            };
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
}

/// The wire's enqueue acknowledgement is valid only after local admission.
fn admit_announced_outgoing(
    store: &velo_chat_store::ChatStore,
    chat: &Jid,
    message_id: &str,
    message: &wa::Message,
    names: &super::chat_names::ChatNameResolveSignal,
    announce: Option<tokio::sync::oneshot::Sender<String>>,
) -> Result<(), String> {
    super::record_outgoing(store, chat, message_id, message, names)?;
    if let Some(announce) = announce {
        let _ = announce.send(message_id.to_owned());
    }
    Ok(())
}

/// The quote behind a reply id, read from the store.
pub(super) async fn quoted_for_reply(
    store: &velo_chat_store::ChatStore,
    chat: &Jid,
    message_id: &str,
) -> Result<velo_core::QuotedMessage, String> {
    let stored = store
        .message(chat, message_id)
        .await
        .map_err(|e| format!("database query failed: {e}"))?
        .ok_or_else(|| format!("no message {message_id} to reply to"))?;
    Ok(quote_of(stored))
}

/// A quote of a stored message, in the words a received quote of it has.
pub(super) fn quote_of(stored: velo_chat_store::StoredMessage) -> velo_core::QuotedMessage {
    // A deletion this account chose to keep readable still has its picture,
    // which is not passed on.
    let media = stored
        .message
        .as_deref()
        .filter(|_| !stored.revoked)
        .map(|message| crate::quoting::Original::of(message).media)
        .unwrap_or_default();
    let (body, kind) = match stored.message.as_deref() {
        Some(message) => crate::quoting::quoted_body(message),
        None if stored.revoked => (velo_core::DELETED_PLACEHOLDER.to_owned(), None),
        None => match quoted_kind_of(&stored.kind) {
            Some(kind) => (String::new(), Some(kind)),
            None => (
                velo_chat_store::message_fallback(&stored.kind).to_owned(),
                None,
            ),
        },
    };
    velo_core::QuotedMessage {
        message_id: stored.id,
        sender: stored.sender_jid.to_string(),
        sender_name: String::new(),
        preview: stored
            .text
            .filter(|text| !text.trim().is_empty())
            .unwrap_or(body),
        kind,
        media,
        from_status: false,
        from_chat: None,
    }
}

/// Add to a quote the picture and the facts its original was stored with.
///
/// A front end quotes what it has in hand, which is often the whole photo and
/// not a thumbnail. Only a quote that lacks something waits for the store.
pub(super) async fn complete_quote(
    store: &velo_chat_store::ChatStore,
    chat: &Jid,
    mut quoted: Option<velo_core::QuotedMessage>,
) -> Option<velo_core::QuotedMessage> {
    use velo_core::QuotedKind;
    let quote = quoted.as_mut()?;
    let lacks = match quote.kind {
        Some(QuotedKind::Audio) => quote.media.duration_secs.is_none(),
        Some(QuotedKind::Document) => quote.media.file_name.is_none(),
        Some(kind) => kind.has_picture() && quote.media.thumbnail.is_empty(),
        None => false,
    };
    if lacks
        && let Ok(stored) = quoted_for_reply(store, chat, &quote.message_id).await
        && stored.kind == quote.kind
    {
        quote.media.fill_from(stored.media);
    }
    quoted
}

/// What the quote bar says about a non-text original.
fn quoted_kind_of(kind: &velo_chat_store::MessageKind) -> Option<velo_core::QuotedKind> {
    use velo_chat_store::MessageKind as Stored;
    match kind {
        Stored::Image => Some(velo_core::QuotedKind::Image),
        Stored::Video | Stored::VideoNote => Some(velo_core::QuotedKind::Video),
        Stored::Audio | Stored::VoiceNote => Some(velo_core::QuotedKind::Audio),
        Stored::Document => Some(velo_core::QuotedKind::Document),
        Stored::Sticker => Some(velo_core::QuotedKind::Sticker),
        Stored::Poll => Some(velo_core::QuotedKind::Poll),
        _ => None,
    }
}

/// A mime from the file extension. Unknown extensions are documents, which
/// promise nothing about what is inside — the same rule the picker keeps.
fn guess_mime(file_name: &str) -> String {
    let ext = file_name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "jfif" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "3gp" => "video/3gpp",
        "mp3" => "audio/mpeg",
        "ogg" | "opus" => "audio/ogg; codecs=opus",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kind decides inline versus document, so a photo with an odd
    /// extension still sends — as a document, which promises nothing.
    #[test]
    fn common_extensions_guess_their_mime() {
        assert_eq!(guess_mime("foto.jpg"), "image/jpeg");
        assert_eq!(guess_mime("foto.PNG"), "image/png");
        assert_eq!(guess_mime("clipe.mp4"), "video/mp4");
        assert_eq!(guess_mime("clipe.m4v"), "video/mp4");
        assert_eq!(guess_mime("clipe.mkv"), "video/x-matroska");
        assert_eq!(guess_mime("foto.HEIC"), "image/heic");
        assert_eq!(guess_mime("foto.avif"), "image/avif");
        assert_eq!(guess_mime("nota.ogg"), "audio/ogg; codecs=opus");
        assert_eq!(guess_mime("doc.pdf"), "application/pdf");
    }

    #[test]
    fn an_unknown_extension_is_a_document() {
        assert_eq!(guess_mime("arquivo.xyz"), "application/octet-stream");
        assert_eq!(guess_mime("sem-extensao"), "application/octet-stream");
    }

    #[test]
    fn quote_bars_name_the_original_kind() {
        use velo_chat_store::MessageKind as Stored;
        assert_eq!(
            quoted_kind_of(&Stored::Image),
            Some(velo_core::QuotedKind::Image)
        );
        assert_eq!(
            quoted_kind_of(&Stored::VoiceNote),
            Some(velo_core::QuotedKind::Audio)
        );
        assert_eq!(quoted_kind_of(&Stored::Text), None);
        assert_eq!(
            quoted_kind_of(&Stored::Poll),
            Some(velo_core::QuotedKind::Poll)
        );
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod announcement_tests {
    use super::*;
    use velo_chat_store::ChatStore;
    use whatsapp_rust::store::SqliteStore;

    /// The window quotes a photo it holds in full; the thumbnail that goes out
    /// is the one the photo was stored with.
    #[tokio::test(flavor = "current_thread")]
    async fn a_quote_takes_what_it_lacks_from_the_stored_original() {
        use velo_core::{QuotedKind, QuotedMedia, QuotedMessage};
        use whatsapp_rust::waproto::protobuf::MessageField;
        const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 1];
        let backend = SqliteStore::open(&format!(
            "file:complete-quote-{}?mode=memory&cache=shared",
            std::process::id()
        ))
        .await
        .unwrap();
        backend
            .database()
            .provision_device(backend.device_id())
            .await
            .unwrap();
        let store = ChatStore::new(&backend).await.unwrap();
        let chat: Jid = "559900000001@s.whatsapp.net".parse().unwrap();
        for (id, view_once) in [("PHOTO", None), ("ONCE", Some(true))] {
            let mut photo = wa::message::ImageMessage::default();
            photo.jpeg_thumbnail = Some(JPEG.to_vec());
            photo.width = Some(1600);
            photo.height = Some(1000);
            photo.view_once = view_once;
            let mut message = wa::Message::default();
            message.image_message = MessageField::some(photo);
            store
                .record_outgoing(&chat, id.to_string(), &message, velo_core::clock::now_utc())
                .unwrap();
        }
        store.flush().await.unwrap();

        let quote = |id: &str, kind| QuotedMessage {
            message_id: id.into(),
            sender: String::new(),
            sender_name: String::new(),
            preview: String::new(),
            kind,
            media: QuotedMedia::default(),
            from_status: false,
            from_chat: None,
        };
        let image = Some(QuotedKind::Image);
        let done = complete_quote(&store, &chat, Some(quote("PHOTO", image)))
            .await
            .unwrap();
        assert_eq!(*done.media.thumbnail, JPEG);
        assert_eq!(done.media.width, Some(1600));
        let once = complete_quote(&store, &chat, Some(quote("ONCE", image)))
            .await
            .unwrap();
        assert!(once.media.thumbnail.is_empty());
        for untouched in [quote("UNKNOWN", image), quote("PHOTO", None)] {
            let done = complete_quote(&store, &chat, Some(untouched.clone())).await;
            assert_eq!(done, Some(untouched));
        }
        assert_eq!(complete_quote(&store, &chat, None).await, None);
        store.close().await.unwrap();
    }

    #[tokio::test(flavor = "current_thread")]
    async fn wire_id_announcement_requires_successful_outgoing_admission() {
        for mode in ["accepted", "full", "stopped"] {
            let backend = SqliteStore::open(&format!(
                "file:wire-announcement-{mode}-{}?mode=memory&cache=shared",
                std::process::id()
            ))
            .await
            .unwrap();
            backend
                .database()
                .provision_device(backend.device_id())
                .await
                .unwrap();
            let store = ChatStore::new(&backend).await.unwrap();
            let chat: Jid = "559900000001@s.whatsapp.net".parse().unwrap();
            let names = super::super::chat_names::ChatNameResolveSignal::new();
            let message = {
                let mut constructed: wa::Message = Default::default();
                constructed.conversation = Some("synthetic queued send".into());
                constructed
            };
            if mode == "full" {
                for index in 0..1024 + 64 {
                    store
                        .record_outgoing(
                            &chat,
                            format!("FILL-{index}"),
                            &message,
                            velo_core::clock::now_utc(),
                        )
                        .unwrap();
                }
            } else if mode == "stopped" {
                store.close().await.unwrap();
            }
            let (announce, mut announced) = tokio::sync::oneshot::channel();
            let result = admit_announced_outgoing(
                &store,
                &chat,
                "WIRE-ID",
                &message,
                &names,
                Some(announce),
            );
            if mode == "accepted" {
                result.unwrap();
                assert_eq!(announced.try_recv().unwrap(), "WIRE-ID");
                store.flush().await.unwrap();
                assert!(store.own_message(&chat, "WIRE-ID").await.unwrap().is_some());
                store.close().await.unwrap();
            } else {
                let error = result.unwrap_err();
                assert!(
                    error.contains(if mode == "full" {
                        "writer queue full"
                    } else {
                        "writer stopped"
                    }),
                    "{error}"
                );
                assert!(
                    matches!(
                        announced.try_recv(),
                        Err(tokio::sync::oneshot::error::TryRecvError::Closed)
                    ),
                    "{mode}: refused sends must not announce an enqueued ID"
                );
                if mode == "full" {
                    assert!(store.flush().await.is_err());
                    store.flush().await.unwrap();
                    assert!(store.own_message(&chat, "WIRE-ID").await.unwrap().is_none());
                    assert!(
                        store
                            .own_message(&chat, "FILL-1023")
                            .await
                            .unwrap()
                            .is_some()
                    );
                    store.close().await.unwrap();
                }
            }
        }
    }
}

/// How many answers a new poll takes. The library refuses zero, which on the
/// wire means "any number", so a poll that takes several allows them all.
fn selectable_answers(options: usize, multiple: bool) -> u32 {
    if multiple {
        u32::try_from(options).unwrap_or(u32::MAX)
    } else {
        1
    }
}

/// The card WhatsApp's own apps write: the `waid` parameter is what makes
/// "Message" and "Add contact" work on the recipient's side.
fn contact_vcard(name: &str, digits: &str) -> String {
    let mut escaped = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '\r' | '\n' => {}
            ';' | ',' | '\\' => {
                escaped.push('\\');
                escaped.push(c);
            }
            other => escaped.push(other),
        }
    }
    format!(
        "BEGIN:VCARD\nVERSION:3.0\nN:;{escaped};;;\nFN:{escaped}\nTEL;type=CELL;type=VOICE;waid={digits}:+{digits}\nEND:VCARD"
    )
}

#[cfg(test)]
mod contact_card_tests {
    #[test]
    fn a_card_names_the_number_whatsapp_opens() {
        let card = super::contact_vcard("Test; Person", "15550001111");
        assert!(card.contains("FN:Test\\; Person"));
        assert!(card.contains("waid=15550001111:+15550001111"));
        assert!(card.starts_with("BEGIN:VCARD") && card.ends_with("END:VCARD"));
    }
}

#[cfg(test)]
mod poll_tests {
    #[test]
    fn a_new_poll_never_asks_for_zero_answers() {
        assert_eq!(super::selectable_answers(4, false), 1);
        assert_eq!(super::selectable_answers(4, true), 4);
        assert_eq!(super::selectable_answers(12, true), 12);
    }
}
