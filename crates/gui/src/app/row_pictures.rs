//! The small pictures in the chat list, of the photo, video or sticker that
//! is a chat's last message.
//!
//! The list asks for the ones of the rows on screen. They are read and made
//! small away from the drawing thread, a few at a time, and a row shows its
//! icon until its picture is there.

use std::ops::Range;
use std::sync::Arc;

use gpui::{AppContext as _, Context, Image, ImageFormat, ImageSource, Task, WeakEntity};
use indexmap::IndexMap;
use velo_core::MediaType;

use super::chat_row::PreviewDetail;
use super::{ChatRow, WhatsAppApp};
use crate::retained_image::RetainedImage;
use crate::session::MediaCache;

/// Many more than fit on a screen. Each is a few kilobytes.
const MOST_KEPT: usize = 240;
/// Read in one go.
const AT_ONCE: usize = 6;
/// The largest file that is read for one.
pub(super) const MOST_BYTES: usize = 24 * 1024 * 1024;
/// Three times the size it is drawn at, for a dense screen.
const WIDTH: u32 = 90;
const HEIGHT: u32 = 60;

#[derive(Default)]
pub(super) struct RowPictures {
    /// `None` for one that could not be read, so it is not tried on every
    /// frame. Oldest first.
    held: IndexMap<String, Option<RetainedImage>>,
    /// Dropped to stop it.
    reading: Option<Task<()>>,
}

impl RowPictures {
    fn keep(&mut self, key: String, picture: Option<RetainedImage>) {
        self.held.insert(key, picture);
        while self.held.len() > MOST_KEPT {
            self.held.shift_remove_index(0);
        }
    }
}

enum Origin {
    Here(Arc<Vec<u8>>),
    Cache(Arc<dyn MediaCache>, String),
}

impl Origin {
    fn read(self) -> Option<Arc<Vec<u8>>> {
        match self {
            Self::Here(bytes) => Some(bytes),
            Self::Cache(cache, key) if cache.defers_message_media() => {
                cache.read_deferred(&key, MOST_BYTES).ok()
            }
            Self::Cache(cache, key) => cache.read(&key).ok(),
        }
    }
}

/// Small, and as a PNG. A sticker is shown whole, everything else fills the
/// frame.
fn small(bytes: &[u8], whole: bool) -> image::ImageResult<Vec<u8>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    // Somebody else chose the dimensions.
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let picture = reader.decode()?;
    let picture = if whole {
        picture.thumbnail(HEIGHT, HEIGHT)
    } else {
        // Reduced coarsely first, a photo has millions of pixels.
        let factor = (f64::from(WIDTH * 2) / f64::from(picture.width().max(1)))
            .max(f64::from(HEIGHT * 2) / f64::from(picture.height().max(1)));
        let picture = if factor < 1. {
            let to = |side: u32| ((f64::from(side) * factor).round() as u32).max(1);
            picture.thumbnail_exact(to(picture.width()), to(picture.height()))
        } else {
            picture
        };
        picture.resize_to_fill(WIDTH, HEIGHT, image::imageops::FilterType::Triangle)
    };
    let mut png = std::io::Cursor::new(Vec::new());
    picture
        .into_rgba8()
        .write_to(&mut png, image::ImageFormat::Png)?;
    Ok(png.into_inner())
}

impl WhatsAppApp {
    /// The picture of a row, once it is there.
    pub(crate) fn row_picture(&self, row: &ChatRow) -> Option<ImageSource> {
        let PreviewDetail::Picture { key, .. } = &row.detail else {
            return None;
        };
        let picture = self.row_pictures.held.get(key)?.as_ref()?;
        Some(picture.source(false))
    }

    /// Whether [`Self::want_row_pictures`] has something to fetch. Asked first,
    /// because the list asks every frame, and an update of the app has every
    /// row of the conversation built again.
    pub(crate) fn wants_row_pictures(&self, rows: &[ChatRow], on_screen: Range<usize>) -> bool {
        !self.wanted_row_pictures(rows, on_screen).is_empty()
    }

    /// The pictures to fetch now: the key, whether it is shown whole, and
    /// where it is.
    fn wanted_row_pictures(
        &self,
        rows: &[ChatRow],
        on_screen: Range<usize>,
    ) -> Vec<(String, bool, Origin)> {
        let mut wanted = Vec::new();
        // The frame after this batch asks for the rest.
        if self.row_pictures.reading.is_some() {
            return wanted;
        }
        for row in rows.get(on_screen).into_iter().flatten() {
            let PreviewDetail::Picture { key, whole } = &row.detail else {
                continue;
            };
            if self.row_pictures.held.contains_key(key) {
                continue;
            }
            let Some(media) = self
                .chat_of_row(row)
                .and_then(|chat| chat.row_message())
                .and_then(|message| message.media.as_ref())
            else {
                continue;
            };
            let origin = if media.data.is_empty() {
                match self.media_cache() {
                    Some(cache) => Origin::Cache(cache, key.clone()),
                    None => continue,
                }
            } else {
                Origin::Here(Arc::clone(&media.data))
            };
            wanted.push((key.clone(), *whole, origin));
            if wanted.len() == AT_ONCE {
                break;
            }
        }
        wanted
    }

    /// Fetch the pictures of the rows on screen that are not there yet.
    pub(crate) fn want_row_pictures(
        &mut self,
        rows: &[ChatRow],
        on_screen: Range<usize>,
        cx: &mut Context<Self>,
    ) {
        let wanted = self.wanted_row_pictures(rows, on_screen);
        if wanted.is_empty() {
            return;
        }
        let read = cx.background_spawn(async move {
            wanted
                .into_iter()
                .map(|(key, whole, origin)| {
                    let png = origin.read().and_then(|bytes| small(&bytes, whole).ok());
                    (key, png)
                })
                .collect::<Vec<_>>()
        });
        self.row_pictures.reading = Some(cx.spawn(async move |app: WeakEntity<Self>, cx| {
            let read = read.await;
            let _ = app.update(cx, |app, cx| {
                app.row_pictures.reading = None;
                for (key, png) in read {
                    let picture =
                        png.map(|png| RetainedImage::new(Image::from_bytes(ImageFormat::Png, png)));
                    app.row_pictures.keep(key, picture);
                }
                cx.notify();
            });
        }));
    }
}

/// Which of a chat's last messages has a picture to show, and under which key.
pub(super) fn picture_of(message: &velo_core::ChatMessage) -> Option<PreviewDetail> {
    let media = message.media.as_ref()?;
    let whole = match media.media_type {
        MediaType::Image | MediaType::Video => false,
        MediaType::Sticker => true,
        MediaType::Audio | MediaType::Document => return None,
    };
    // The small one first, where there are two.
    let key = media
        .preview_cache_key
        .clone()
        .or_else(|| media.cache_key.clone())
        .or_else(|| (!media.data.is_empty()).then(|| format!("message-{}", message.id)))?;
    Some(PreviewDetail::Picture { key, whole })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(width, height)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    fn size_of(png: &[u8]) -> (u32, u32) {
        let picture = image::load_from_memory(png).unwrap();
        (picture.width(), picture.height())
    }

    #[test]
    fn a_photo_fills_the_frame_and_a_sticker_is_whole() {
        for (width, height) in [(1600, 1000), (300, 2000), (20, 20), (2000, 3)] {
            let small = small(&picture(width, height), false).unwrap();
            assert_eq!(size_of(&small), (WIDTH, HEIGHT));
        }
        assert_eq!(size_of(&small(&picture(512, 256), true).unwrap()), (60, 30));
        assert!(small(b"not a picture", false).is_err());
    }

    #[test]
    fn only_so_many_are_kept() {
        let mut pictures = RowPictures::default();
        for n in 0..MOST_KEPT + 5 {
            pictures.keep(n.to_string(), None);
        }
        assert_eq!(pictures.held.len(), MOST_KEPT);
        assert!(!pictures.held.contains_key("4"));
        assert!(pictures.held.contains_key("5"));
    }
}
