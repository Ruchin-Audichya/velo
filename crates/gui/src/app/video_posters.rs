//! First-frame posters for videos whose message carries no still picture.
//!
//! WhatsApp normally sends a small JPEG thumbnail beside a video, but rows
//! restored from history may arrive without one. Decoding the first frame from
//! the video file is enough to draw the tile without playing it, and the result
//! is kept in memory for the visible bubbles and as a small JPEG in the data
//! folder so it survives restarts and a cleared media cache.

use super::media_ctl::document_state_matches;
use super::*;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui::RenderImage;
use velo_core::MediaType;

const POSTER_DIR: &str = "video-posters";
const POSTER_EDGE: u32 = 640;
const POSTER_QUALITY: u8 = 80;
const MAX_POSTERS: usize = 64;

#[derive(Clone)]
struct Job {
    identity: String,
    ticket: u64,
    has_bytes: bool,
}

#[derive(Default)]
pub(super) struct Posters {
    /// The generated poster for a message, beside the identity it belongs to.
    images: IndexMap<String, (String, Arc<RenderImage>)>,
    jobs: HashMap<String, Job>,
    failed: HashMap<String, String>,
    ticket: u64,
}

impl Posters {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn image(&self, message_id: &str) -> Option<Arc<RenderImage>> {
        self.images
            .get(message_id)
            .map(|(_, image)| Arc::clone(image))
    }

    pub(super) fn needs(&self, message_id: &str, media: &MediaContent) -> bool {
        if cfg!(target_family = "wasm")
            || media.media_type != MediaType::Video
            || media.has_still_image()
        {
            return false;
        }
        let identity = poster_identity(message_id, media);
        if self
            .images
            .get(message_id)
            .is_some_and(|(seen, _)| *seen == identity)
        {
            return false;
        }
        if self
            .jobs
            .get(message_id)
            .is_some_and(|job| job.identity == identity)
        {
            return false;
        }
        if self
            .failed
            .get(message_id)
            .is_some_and(|seen| *seen == identity)
        {
            return false;
        }
        let has_bytes = !media.data.is_empty() && !media.data_is_preview;
        has_bytes || persistent_poster_key(media).is_some()
    }

    fn begin(&mut self, message_id: &str, identity: String, has_bytes: bool) -> u64 {
        self.ticket = self.ticket.wrapping_add(1);
        let ticket = self.ticket;
        self.jobs.insert(
            message_id.to_owned(),
            Job {
                identity,
                ticket,
                has_bytes,
            },
        );
        ticket
    }

    fn finish(&mut self, message_id: &str, identity: &str, ticket: u64) -> bool {
        let current = self
            .jobs
            .get(message_id)
            .is_some_and(|job| job.ticket == ticket && job.identity == identity);
        if current {
            self.jobs.remove(message_id);
        }
        current
    }

    fn remember(&mut self, message_id: &str, identity: String, image: Arc<RenderImage>) {
        self.failed.remove(message_id);
        self.images.shift_remove(message_id);
        self.images.insert(message_id.to_owned(), (identity, image));
        while self.images.len() > MAX_POSTERS {
            self.images.shift_remove_index(0);
        }
    }

    fn remember_failed(&mut self, message_id: &str, identity: String) {
        self.failed.insert(message_id.to_owned(), identity);
    }

    fn clear_failed_identity(&mut self, identity: &str) {
        self.failed.retain(|_, seen| seen != identity);
    }
}

/// The key that identifies a video's poster. The encrypted file hash is shared
/// by every message carrying the same video; a cache key or message id is the
/// fallback for media that has no download metadata.
fn poster_identity(message_id: &str, media: &MediaContent) -> String {
    persistent_poster_key(media).unwrap_or_else(|| format!("m-{message_id}"))
}

/// The file name key for a persisted poster, when one can be named safely.
fn persistent_poster_key(media: &MediaContent) -> Option<String> {
    media
        .downloadable
        .as_ref()
        .and_then(|downloadable| velo_core::download_cache_key(downloadable.content_hash()))
        .or_else(|| media.cache_key.clone().filter(|key| safe_key(key)))
}

fn safe_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 100
        && !key.starts_with('.')
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

impl WhatsAppApp {
    /// Whether a visible video row is waiting for a poster.
    pub(crate) fn needs_video_poster(&self, message_id: &str, media: &MediaContent) -> bool {
        self.video_posters.needs(message_id, media)
    }

    /// Ask for a message's poster, without starting duplicate work.
    pub(crate) fn request_video_poster(
        &mut self,
        chat_jid: &str,
        message_id: &str,
        cx: &mut Context<Self>,
    ) {
        self.start_video_poster(chat_jid, message_id, None, cx);
    }

    /// Make a poster from full video bytes that just arrived outside the
    /// message's data field (an automatic download), and persist it.
    pub(crate) fn ensure_video_poster_from_bytes(
        &mut self,
        chat_jid: &str,
        message_id: &str,
        bytes: &Arc<Vec<u8>>,
        cx: &mut Context<Self>,
    ) {
        self.start_video_poster(chat_jid, message_id, Some(Arc::clone(bytes)), cx);
    }

    fn start_video_poster(
        &mut self,
        chat_jid: &str,
        message_id: &str,
        bytes: Option<Arc<Vec<u8>>>,
        cx: &mut Context<Self>,
    ) {
        if cfg!(target_family = "wasm") {
            return;
        }
        let (identity, persist_key, local_bytes) = {
            let Some(message) = self
                .chat_named(chat_jid)
                .and_then(|chat| chat.messages.iter().find(|m| m.id == message_id))
            else {
                return;
            };
            if message.revoked || crate::labs::hidden_by_delete(message) {
                return;
            }
            let Some(media) = message.media.as_ref() else {
                return;
            };
            if media.media_type != MediaType::Video {
                return;
            }
            if bytes.is_none() && media.has_still_image() {
                return;
            }
            let identity = poster_identity(message_id, media);
            let persist_key = persistent_poster_key(media);
            let local_bytes = bytes.or_else(|| {
                (!media.data.is_empty() && !media.data_is_preview).then(|| Arc::clone(&media.data))
            });
            if local_bytes.is_none() && persist_key.is_none() {
                return;
            }
            if self
                .video_posters
                .images
                .get(message_id)
                .is_some_and(|(seen, _)| *seen == identity)
            {
                return;
            }
            if let Some(job) = self.video_posters.jobs.get(message_id)
                && job.identity == identity
                && (job.has_bytes || local_bytes.is_none())
            {
                return;
            }
            if local_bytes.is_none()
                && self
                    .video_posters
                    .failed
                    .get(message_id)
                    .is_some_and(|seen| *seen == identity)
            {
                return;
            }
            (identity, persist_key, local_bytes)
        };
        if local_bytes.is_some() {
            self.video_posters.failed.remove(message_id);
        }
        let ticket = self
            .video_posters
            .begin(message_id, identity.clone(), local_bytes.is_some());
        let generation = self.document_state_generation;
        let account = self.account_scope();
        let chat = chat_jid.to_owned();
        let id = message_id.to_owned();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let prepared = cx
                .background_spawn(async move {
                    prepare_poster(
                        persist_key.as_deref(),
                        local_bytes.as_deref().map(Vec::as_slice),
                    )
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
                if !app.video_posters.finish(&id, &identity, ticket) {
                    return;
                }
                let current_identity = app
                    .chat_named(&chat)
                    .and_then(|chat| chat.messages.iter().find(|m| m.id == id))
                    .and_then(|message| message.media.as_ref())
                    .map(|media| poster_identity(&id, media));
                if current_identity.as_deref() != Some(identity.as_str()) {
                    return;
                }
                match prepared {
                    Ok(image) => {
                        app.video_posters.remember(&id, identity.clone(), image);
                        app.video_posters.clear_failed_identity(&identity);
                        app.invalidate_message_cache(&chat, cx);
                        cx.notify();
                    }
                    Err(error) => {
                        debug!("could not prepare poster for video {id}: {error}");
                        app.video_posters.remember_failed(&id, identity);
                    }
                }
            });
        })
        .detach();
    }
}

fn prepare_poster(
    persist_key: Option<&str>,
    bytes: Option<&[u8]>,
) -> Result<Arc<RenderImage>, String> {
    if let Some(key) = persist_key {
        match load_persisted_poster(key) {
            Ok(Some(image)) => return Ok(image),
            Ok(None) => {}
            Err(error) => debug!("unreadable cached poster {key}: {error}"),
        }
    }
    let Some(bytes) = bytes else {
        return Err("video bytes are not available".into());
    };
    let (image, jpeg) = render_first_frame(bytes)?;
    if let Some(key) = persist_key
        && let Err(error) = store_persisted_poster(key, &jpeg)
    {
        debug!("could not save poster {key}: {error}");
    }
    Ok(image)
}

fn render_first_frame(bytes: &[u8]) -> Result<(Arc<RenderImage>, Vec<u8>), String> {
    let picture = velo_video::first_picture(bytes).map_err(|error| error.to_string())?;
    encode_first_picture(picture)
}

fn encode_first_picture(
    picture: velo_video::Picture,
) -> Result<(Arc<RenderImage>, Vec<u8>), String> {
    let image = image::RgbImage::from_raw(picture.width, picture.height, picture.rgb)
        .ok_or_else(|| "first picture dimensions do not match its pixels".to_string())?;
    let picture = image::DynamicImage::ImageRgb8(image);
    let small = if picture.width().max(picture.height()) > POSTER_EDGE {
        picture.thumbnail(POSTER_EDGE, POSTER_EDGE)
    } else {
        picture
    };
    let rgb = small.to_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, POSTER_QUALITY)
        .encode_image(&rgb)
        .map_err(|error| error.to_string())?;
    let render = render_image_from_rgb8(&rgb)?;
    Ok((render, jpeg))
}

fn render_image_from_rgb8(rgb: &image::RgbImage) -> Result<Arc<RenderImage>, String> {
    let (width, height) = rgb.dimensions();
    if width == 0 || height == 0 {
        return Err("empty poster".into());
    }
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for pixel in rgb.pixels() {
        pixels.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
    }
    let image = image::RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| "poster dimensions do not match its pixels".to_string())?;
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(image)
    ])))
}

fn decode_poster(bytes: &[u8]) -> Result<Arc<RenderImage>, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(POSTER_EDGE.max(1024));
    limits.max_image_height = Some(POSTER_EDGE.max(1024));
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let picture = reader.decode().map_err(|error| error.to_string())?;
    let picture = if picture.width().max(picture.height()) > POSTER_EDGE {
        picture.thumbnail(POSTER_EDGE, POSTER_EDGE)
    } else {
        picture
    };
    let mut rgba = picture.into_rgba8();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(rgba)
    ])))
}

#[cfg(not(target_family = "wasm"))]
fn poster_path(key: &str) -> Option<PathBuf> {
    if !safe_key(key) {
        return None;
    }
    Some(
        velo_ipc::data_dir()?
            .join(POSTER_DIR)
            .join(format!("{key}.jpg")),
    )
}

#[cfg(not(target_family = "wasm"))]
fn load_persisted_poster(key: &str) -> Result<Option<Arc<RenderImage>>, String> {
    let Some(path) = poster_path(key) else {
        return Ok(None);
    };
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    match decode_poster(&bytes) {
        Ok(image) => Ok(Some(image)),
        Err(error) => {
            let _ = std::fs::remove_file(&path);
            Err(error)
        }
    }
}

#[cfg(target_family = "wasm")]
fn load_persisted_poster(_key: &str) -> Result<Option<Arc<RenderImage>>, String> {
    Ok(None)
}

#[cfg(not(target_family = "wasm"))]
fn store_persisted_poster(key: &str, jpeg: &[u8]) -> Result<(), String> {
    let Some(path) = poster_path(key) else {
        return Err("no poster storage".into());
    };
    write_poster(&path, jpeg)
}

#[cfg(target_family = "wasm")]
fn store_persisted_poster(_key: &str, _jpeg: &[u8]) -> Result<(), String> {
    Ok(())
}

#[cfg(any(not(target_family = "wasm"), test))]
fn write_poster(path: &std::path::Path, jpeg: &[u8]) -> Result<(), String> {
    let Some(dir) = path.parent() else {
        return Err("poster path has no directory".into());
    };
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let tmp = dir.join(format!(
        ".poster-write-{}-{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let result = std::fs::write(&tmp, jpeg).and_then(|_| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    match result {
        Ok(()) => Ok(()),
        // Another writer may have installed the same content-addressed poster.
        Err(_) if path.exists() => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    #[test]
    fn a_poster_keeps_its_shape_and_colors_through_jpeg() {
        let width = 800;
        let height = 400;
        let picture = velo_video::Picture {
            width,
            height,
            rgb: [230u8, 20, 30]
                .into_iter()
                .cycle()
                .take(width as usize * height as usize * 3)
                .collect(),
        };
        let (render, jpeg) = encode_first_picture(picture).unwrap();
        let size = render.size(0);
        assert_eq!((u32::from(size.width), u32::from(size.height)), (640, 320));
        let pixels = render.as_bytes(0).unwrap();
        assert!(pixels[2] > 200 && pixels[1] < 80 && pixels[0] < 80, "BGRA");
        assert_eq!(pixels[3], 255);

        let decoded = decode_poster(&jpeg).unwrap();
        let size = decoded.size(0);
        assert_eq!((u32::from(size.width), u32::from(size.height)), (640, 320));
        let pixels = decoded.as_bytes(0).unwrap();
        assert!(pixels[2] > 200 && pixels[1] < 80 && pixels[0] < 80, "BGRA");
        assert_eq!(pixels[3], 255);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("poster.jpg");
        write_poster(&path, &jpeg).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), jpeg);
    }

    #[gpui::test]
    fn a_video_with_no_thumbnail_gets_a_poster_without_playing(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let app = cx.update(|cx| cx.new(WhatsAppApp::new));
        let bytes = Arc::new(crate::video::synthetic_clip(40));
        app.update(cx, |app, cx| {
            let mut media = velo_core::MediaContent::video(Arc::new(Vec::new()), Some(1));
            media.adopt_full_bytes(Arc::clone(&bytes));
            media.mime_type = "video/mp4".into();
            let mut message =
                velo_core::ChatMessage::new_incoming("v".into(), "peer".into(), String::new());
            message.media = Some(media);
            let mut chat = velo_core::Chat::new("peer".into());
            chat.messages.push(message);
            app.chats = vec![Arc::new(chat)];
            assert!(app.needs_video_poster("v", app.chats[0].messages[0].media.as_ref().unwrap()));
            app.request_video_poster("peer", "v", cx);
        });
        cx.run_until_parked();
        app.read_with(cx, |app, _| {
            let poster = app
                .video_poster("v")
                .expect("poster generated in background");
            let size = poster.size(0);
            assert_eq!((size.width.0, size.height.0), (128, 96));
            assert!(!app.needs_video_poster("v", app.chats[0].messages[0].media.as_ref().unwrap()));
        });
    }
}
