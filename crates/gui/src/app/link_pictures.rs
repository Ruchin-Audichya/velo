//! The larger pictures of link previews.
//!
//! A message names one and carries at most a tiny copy. The picture is
//! fetched when a message that has it is on screen, from WhatsApp's media
//! servers alone: the page itself is never asked, because that would tell a
//! stranger who read the message and from where.

use std::cell::Cell;

use super::*;
use velo_core::{DownloadableMedia, LinkPreview};

/// Pictures kept. The one not drawn for the longest time goes first.
const HELD: usize = 48;
const MISSES: usize = 256;
/// Fetched at once.
const AT_ONCE: usize = 3;

/// What there is to draw where a link's larger picture belongs.
#[derive(Clone)]
pub(crate) enum LinkPicture {
    Loading,
    Here(RetainedImage),
    /// It could not be had, which was found out in the view that is open.
    Failed,
}

enum Place {
    /// Asked for, or to be asked for once there is a connection.
    Waiting,
    Here(RetainedImage),
    Failed {
        /// The servers do not have it any more.
        gone: bool,
    },
    /// Known to be gone when the chat was opened: nothing is drawn for it.
    Gone,
}

struct Held {
    place: Place,
    drawn: Cell<u64>,
}

/// By the hash of the picture, so the same link in two messages is one.
#[derive(Default)]
pub(super) struct LinkPictures {
    held: HashMap<String, Held>,
    running: usize,
    clock: Cell<u64>,
}

fn key_of(picture: &DownloadableMedia) -> Option<String> {
    velo_core::download_cache_key(picture.content_hash())
}

impl LinkPictures {
    fn tick(&self) -> u64 {
        self.clock.set(self.clock.get() + 1);
        self.clock.get()
    }

    fn picture(&self, picture: &DownloadableMedia) -> Option<LinkPicture> {
        let Some(held) = self.held.get(&key_of(picture)?) else {
            return Some(LinkPicture::Loading);
        };
        held.drawn.set(self.tick());
        match &held.place {
            Place::Waiting => Some(LinkPicture::Loading),
            Place::Here(image) => Some(LinkPicture::Here(image.clone())),
            Place::Failed { .. } => Some(LinkPicture::Failed),
            Place::Gone => None,
        }
    }

    fn is_unasked(&self, picture: &DownloadableMedia) -> bool {
        self.running < AT_ONCE && key_of(picture).is_some_and(|key| !self.held.contains_key(&key))
    }

    fn put(&mut self, key: String, place: Place) {
        // A failed preview must neither evict a useful image nor grow the
        // map forever. Keep a separate history of misses across chat opens.
        // Waiting entries are owned by the in-flight requests.
        let budget = match place {
            Place::Here(_) => HELD,
            Place::Failed { .. } | Place::Gone => MISSES,
            Place::Waiting => 0,
        };
        if budget > 0 && self.held.len() >= budget {
            let mut count = 0;
            let oldest = self
                .held
                .iter()
                .filter(|(other, entry)| {
                    *other != &key
                        && match place {
                            Place::Here(_) => matches!(entry.place, Place::Here(_)),
                            _ => matches!(entry.place, Place::Failed { .. } | Place::Gone),
                        }
                })
                .inspect(|_| count += 1)
                .min_by_key(|(_, entry)| entry.drawn.get());
            if count >= budget
                && let Some((old, _)) = oldest
            {
                let old = old.clone();
                self.held.remove(&old);
            }
        }
        let drawn = Cell::new(self.tick());
        self.held.insert(key, Held { place, drawn });
    }

    /// The connection is back: ask for what did not come, in the open view.
    pub(super) fn reconnected(&mut self) {
        // The answers still out went with the old connection.
        self.running = 0;
        self.held.retain(|_, held| {
            !matches!(held.place, Place::Waiting | Place::Failed { gone: false })
        });
    }

    /// A chat is opened: what only failed may be asked for again, and what is
    /// gone keeps no place any more.
    pub(super) fn retry(&mut self) {
        self.held
            .retain(|_, held| !matches!(held.place, Place::Failed { gone: false }));
        for held in self.held.values_mut() {
            if matches!(held.place, Place::Failed { gone: true }) {
                held.place = Place::Gone;
            }
        }
    }
}

impl WhatsAppApp {
    /// The larger picture of a link, or `None` for a link without one.
    pub(crate) fn link_picture(&self, preview: &LinkPreview) -> Option<LinkPicture> {
        // Without a bound on the download only the tiny copy is shown.
        if !crate::platform::channel_preview::AUTOMATIC {
            return None;
        }
        self.link_pictures.picture(preview.picture.as_ref()?)
    }

    /// The picture a message on screen is still to ask for.
    pub(crate) fn unasked_link_picture(&self, message: &ChatMessage) -> Option<DownloadableMedia> {
        let picture = message.link_preview.as_ref()?.picture.as_ref()?;
        (crate::platform::channel_preview::AUTOMATIC
            && !message.revoked
            && self.is_connected()
            && self.link_pictures.is_unasked(picture))
        .then(|| (**picture).clone())
    }

    pub(crate) fn want_link_picture(&mut self, picture: DownloadableMedia, cx: &mut Context<Self>) {
        if !self.link_pictures.is_unasked(&picture) {
            return;
        }
        let Some(key) = key_of(&picture) else { return };
        self.link_pictures.put(key.clone(), Place::Waiting);
        let Some(client) = &self.client else { return };
        let answer = client.download_downloadable_media(picture);
        self.link_pictures.running += 1;
        let generation = self.document_state_generation;
        let account = self.account_scope();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let answer = download_with_timeout(answer).await;
            let _ = entity.update(cx, |app, cx| {
                if !media_ctl::document_state_matches(
                    app.document_state_generation,
                    &app.account_scope(),
                    generation,
                    &account,
                ) {
                    return;
                }
                app.link_pictures.running = app.link_pictures.running.saturating_sub(1);
                app.adopt_link_picture(key, answer);
                cx.notify();
            });
        })
        .detach();
    }

    /// A made-up larger picture, as if it had been loaded.
    #[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
    pub(super) fn review_link_picture(&mut self, preview: &mut LinkPreview) {
        let picture = tests::stored(9);
        let bytes = include_bytes!("../../assets/wallpapers/sunset-coast.jpg");
        self.adopt_link_picture(key_of(&picture).unwrap(), Ok(Arc::new(bytes.to_vec())));
        preview.picture = Some(Box::new(picture));
    }

    fn adopt_link_picture(&mut self, key: String, answer: Result<Arc<Vec<u8>>, Failure>) {
        let place = match answer {
            Ok(bytes) if media_ctl::has_a_size(&bytes) => {
                Place::Here(media_ctl::retained_picture(&bytes))
            }
            Ok(_) => Place::Failed { gone: false },
            // Nothing is wrong with the picture while there is no connection.
            Err(_) if !self.is_connected() => Place::Waiting,
            Err(failure) => {
                info!("No picture for a link: {failure}");
                Place::Failed {
                    gone: !failure.retryable,
                }
            }
        };
        self.link_pictures.put(key, place);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(width, height, image::Rgb([90, 140, 170]))
            .write_to(&mut bytes, image::ImageFormat::Jpeg)
            .unwrap();
        bytes.into_inner()
    }

    /// Put a picture where the review wants to see it.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    pub(crate) fn place(app: &mut WhatsAppApp, hash: u8, picture: LinkPicture) {
        let place = match picture {
            LinkPicture::Loading => Place::Waiting,
            LinkPicture::Here(image) => Place::Here(image),
            LinkPicture::Failed => Place::Failed { gone: false },
        };
        app.link_pictures.put(key_of(&stored(hash)).unwrap(), place);
    }

    pub(crate) fn stored(hash: u8) -> DownloadableMedia {
        DownloadableMedia {
            direct_path: "/v/link-picture".into(),
            media_key: vec![1; 32],
            file_enc_sha256: vec![hash; 32],
            file_sha256: Vec::new(),
            static_url: None,
            is_thumbnail: true,
            file_length: 0,
            mime_type: "image/jpeg".into(),
            duration_secs: None,
            download_type: wacore::download::MediaType::LinkThumbnail,
        }
    }

    fn app(cx: &mut gpui::TestAppContext) -> Entity<WhatsAppApp> {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
            cx.new(|cx| {
                let mut app = WhatsAppApp::new(cx);
                app.app_state = AppState::Connected;
                app
            })
        })
    }

    fn message(hash: u8) -> ChatMessage {
        let url = "https://harbourwalk.example/routes";
        let mut message = ChatMessage::new_incoming("L".into(), "p@lid".into(), url.into());
        message.link_preview = LinkPreview::new(url, "The harbour walk", "")
            .map(|preview| preview.with_picture(Some(stored(hash)), Some((1200, 628))));
        message
    }

    #[gpui::test]
    fn a_picture_is_asked_for_once_and_kept(cx: &mut gpui::TestAppContext) {
        let app = app(cx);
        app.update(cx, |app, cx| {
            let message = message(1);
            let preview = message.link_preview.as_ref().unwrap();
            assert!(matches!(
                app.link_picture(preview),
                Some(LinkPicture::Loading)
            ));
            let wanted = app.unasked_link_picture(&message).expect("not asked yet");
            assert!(wanted.is_link_picture(), "from the media servers");
            let key = key_of(&wanted).unwrap();
            app.want_link_picture(wanted, cx);
            assert!(app.unasked_link_picture(&message).is_none());
            app.adopt_link_picture(key, Ok(Arc::new(jpeg(1200, 628))));
            assert!(matches!(
                app.link_picture(preview),
                Some(LinkPicture::Here(_))
            ));
            app.link_pictures.retry();
            assert!(app.unasked_link_picture(&message).is_none());
        });
    }

    #[gpui::test]
    fn a_lost_picture_fails_in_this_view_and_leaves_no_place_in_the_next(
        cx: &mut gpui::TestAppContext,
    ) {
        let app = app(cx);
        app.update(cx, |app, _| {
            let gone = message(2);
            let failed = message(3);
            let preview = |message: &ChatMessage| message.link_preview.clone().unwrap();
            let key = |message: &ChatMessage| key_of(&preview(message).picture.unwrap()).unwrap();
            app.adopt_link_picture(key(&gone), Err(Failure::permanent("gone")));
            app.adopt_link_picture(key(&failed), Err(Failure::worth_retrying("network")));
            for message in [&gone, &failed] {
                assert!(matches!(
                    app.link_picture(&preview(message)),
                    Some(LinkPicture::Failed)
                ));
                assert!(app.unasked_link_picture(message).is_none(), "no loop");
            }
            app.link_pictures.retry();
            assert!(app.link_picture(&preview(&gone)).is_none());
            assert!(app.unasked_link_picture(&gone).is_none());
            assert!(app.unasked_link_picture(&failed).is_some());
        });
    }

    #[gpui::test]
    fn bytes_that_are_no_picture_are_a_failure(cx: &mut gpui::TestAppContext) {
        let app = app(cx);
        app.update(cx, |app, _| {
            app.adopt_link_picture("d-x".into(), Ok(Arc::new(b"<html>".to_vec())));
            assert!(matches!(
                app.link_pictures.held["d-x"].place,
                Place::Failed { gone: false }
            ));
        });
    }

    #[test]
    fn misses_stay_bounded_without_evicting_images_or_pending_work() {
        let mut pictures = LinkPictures::default();
        let image = media_ctl::retained_picture(&jpeg(8, 8));
        pictures.put("ok".into(), Place::Here(image));
        pictures.put("pending".into(), Place::Waiting);
        for i in 0..MISSES * 2 {
            pictures.put(i.to_string(), Place::Waiting);
            pictures.put(i.to_string(), Place::Failed { gone: true });
            pictures.retry();
        }
        assert_eq!(pictures.held.len(), MISSES + 2);
        assert!(pictures.held.contains_key("ok"));
        assert!(pictures.held.contains_key("pending"));
        assert!(!pictures.held.contains_key("0"));
        pictures.reconnected();
        assert!(!pictures.held.contains_key("pending"));
    }

    #[test]
    fn the_pictures_held_are_bounded_and_the_last_drawn_stay() {
        let mut pictures = LinkPictures::default();
        let image = media_ctl::retained_picture(&Arc::new(jpeg(16, 16)));
        for n in 0..HELD {
            pictures.put(
                key_of(&stored(n as u8)).unwrap(),
                Place::Here(image.clone()),
            );
        }
        pictures.picture(&stored(0));
        pictures.put(key_of(&stored(200)).unwrap(), Place::Here(image));
        assert_eq!(pictures.held.len(), HELD);
        assert!(pictures.held.contains_key(&key_of(&stored(0)).unwrap()));
        assert!(!pictures.held.contains_key(&key_of(&stored(1)).unwrap()));
    }
}
