//! Decoded assets live as long as the cache or a painted element needs them.
//!
//! GPUI's global asset cache retains completed decodes until explicitly removed.
//! Dropping the encoded image alone does not remove its decoded pixels. Each
//! image therefore owns its decode entities, and each painted element leases
//! the entity through element state. The last owner retires the asset and its
//! atlas tiles after window updates unwind. Pending GPUI loads are cancelled
//! by the same removal, so late work cannot repopulate an abandoned entry.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
};

use gpui::{
    App, AppContext as _, Asset, ElementId, Entity, Global, Image, ImageCacheError, ImageSource,
    Pixels, RenderImage, WeakEntity,
};

/// How wide the bundled emoji are drawn. From there on they are painted as
/// they are.
const EMOJI_STRIKE: u32 = 136;

#[derive(Clone)]
pub(crate) struct RetainedImage(Rc<Inner>);

struct Inner {
    image: Arc<Image>,
    pixel_bytes: Cell<usize>,
    charged: Cell<u8>,
    assets: RefCell<HashMap<DecodeKind, Entity<Decoded>>>,
}

struct Decoded {
    source: Source,
    output: Option<Arc<RenderImage>>,
}

// GPUI Image IDs are content-derived. Independent messages with identical
// bytes must share retirement ownership as well as the global asset key.
#[derive(Default)]
struct Assets(HashMap<(u64, DecodeKind), WeakEntity<Decoded>>);

impl Global for Assets {}

#[derive(Copy, Clone, Hash, PartialEq, Eq)]
enum DecodeKind {
    Original,
    Sticker,
    SoftPreview,
    Timeline,
    Gallery,
    /// The picture beside a quoted message.
    Quote,
    /// The top of a document's first page, in a box this many thousandths as
    /// wide as it is high.
    Page(u32),
    /// An emoji at the size it is painted, in device pixels.
    Emoji(u32),
}

impl DecodeKind {
    fn original(sticker: bool) -> Self {
        if sticker {
            Self::Sticker
        } else {
            Self::Original
        }
    }

    /// Which decodes an image has been charged for. Emoji sizes share one.
    fn bit(self) -> u8 {
        match self {
            Self::Original => 1,
            Self::Sticker => 1 << 1,
            Self::SoftPreview => 1 << 2,
            Self::Timeline => 1 << 3,
            Self::Gallery => 1 << 4,
            Self::Emoji(_) => 1 << 5,
            Self::Quote => 1 << 6,
            Self::Page(_) => 1 << 7,
        }
    }
}

#[derive(Clone, Hash)]
struct Source {
    image: Arc<Image>,
    kind: DecodeKind,
}

// Reduce the preview before filtering, then let the GPU scale the soft
// texture. No original file is decoded or modified by this path.
fn soft_preview(bytes: &[u8]) -> image::ImageResult<Arc<RenderImage>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let mut pixels = reader.decode()?.thumbnail(48, 48).blur(2.25).into_rgba8();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(pixels)
    ])))
}

/// The part of a page that fills a box of this shape: all of its width, from the
/// top down, because that is where a title stands. Of a page wider than the
/// box, the middle.
fn page_crop(width: u32, height: u32, shape: u32) -> (u32, u32, u32, u32) {
    let (w, h, shape) = (u64::from(width), u64::from(height), u64::from(shape.max(1)));
    let tall = (w * 1000).div_ceil(shape).max(1);
    if tall <= h {
        return (0, 0, width, tall as u32);
    }
    let wide = (h * shape / 1000).clamp(1, w);
    (((w - wide) / 2) as u32, 0, wide as u32, height)
}

/// The longest side a page picture may declare.
const MAX_PAGE_EDGE: u32 = 4096;

/// Whether these bytes begin like a picture [`page_top`] will decode.
pub(crate) fn is_page(bytes: &[u8]) -> bool {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .is_ok_and(|reader| {
            reader.into_dimensions().is_ok_and(|(width, height)| {
                width.min(height) > 0 && width.max(height) <= MAX_PAGE_EDGE
            })
        })
}

/// A sender chose what this picture declares, so its size is bounded before
/// anything is decoded.
fn page_top(bytes: &[u8], shape: u32) -> image::ImageResult<Arc<RenderImage>> {
    const EDGE: u32 = 768;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PAGE_EDGE);
    limits.max_image_height = Some(MAX_PAGE_EDGE);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let page = reader.decode()?;
    let (x, y, width, height) = page_crop(page.width(), page.height(), shape);
    let mut top = page.crop_imm(x, y, width, height);
    if width.max(height) > EDGE {
        top = top.thumbnail(EDGE, EDGE);
    }
    let mut pixels = top.into_rgba8();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(pixels)
    ])))
}

// Only still JPEGs use reduced textures. The viewer and exports keep
// their original source, and animated formats retain their playback.
fn scaled_photo(bytes: &[u8], edge: u32) -> image::ImageResult<Arc<RenderImage>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let picture = reader.decode()?;
    // A small one is not made larger here: the GPU does that as well.
    let mut pixels = if picture.width().max(picture.height()) > edge {
        picture.thumbnail(edge, edge)
    } else {
        picture
    }
    .into_rgba8();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(pixels)
    ])))
}

/// The longest side a quote's picture keeps. It is painted at 60 at most.
const QUOTE_EDGE: u32 = 192;

/// A picture of a few kilobytes can declare a great many pixels, so what it
/// may take to decode is bounded; past that it is refused like a broken one.
/// The bound lets an ordinary photo through, for a quote that uses the one
/// already in the chat.
fn quote_picture(bytes: &[u8]) -> image::ImageResult<Arc<RenderImage>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16 * 1024);
    limits.max_image_height = Some(16 * 1024);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let picture = reader.decode()?;
    let mut pixels = if picture.width().max(picture.height()) > QUOTE_EDGE {
        picture.thumbnail(QUOTE_EDGE, QUOTE_EDGE)
    } else {
        picture
    }
    .into_rgba8();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(pixels)
    ])))
}

/// An emoji strike is 136 pixels wide. The GPU samples four of them per
/// painted pixel, so at text size it skips most of the picture and the emoji
/// looks ragged. This averages all of it down to the size it is painted.
fn scaled_emoji(bytes: &[u8], edge: u32) -> image::ImageResult<Arc<RenderImage>> {
    let strike = image::load_from_memory(bytes)?.into_rgba8();
    let side = strike.width().max(strike.height());
    let left = (side - strike.width()) / 2;
    let top = (side - strike.height()) / 2;
    // Premultiplied while it is filtered: the colour of a clear pixel would
    // otherwise darken the edge.
    let mut square = image::Rgba32FImage::new(side, side);
    for (x, y, pixel) in strike.enumerate_pixels() {
        let [r, g, b, a] = pixel.0.map(|channel| f32::from(channel) / 255.0);
        square.put_pixel(x + left, y + top, image::Rgba([r * a, g * a, b * a, a]));
    }
    let small =
        image::imageops::resize(&square, edge, edge, image::imageops::FilterType::CatmullRom);
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut pixels = image::RgbaImage::new(edge, edge);
    for (out, pixel) in pixels.pixels_mut().zip(small.pixels()) {
        let [r, g, b, a] = pixel.0;
        if a > 0.0 {
            // BGRA, as GPUI wants it.
            out.0 = [byte(b / a), byte(g / a), byte(r / a), byte(a)];
        }
    }
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(pixels)
    ])))
}

struct Decoder;

impl Asset for Decoder {
    type Source = Source;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(source: Source, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            if matches!(source.kind, DecodeKind::Timeline | DecodeKind::Gallery) {
                scaled_photo(
                    &source.image.bytes,
                    if source.kind == DecodeKind::Timeline {
                        768
                    } else {
                        384
                    },
                )
                .map_err(Into::into)
            } else if let DecodeKind::Emoji(edge) = source.kind {
                scaled_emoji(&source.image.bytes, edge).map_err(Into::into)
            } else if source.kind == DecodeKind::Quote {
                quote_picture(&source.image.bytes).map_err(Into::into)
            } else if let DecodeKind::Page(shape) = source.kind {
                page_top(&source.image.bytes, shape).map_err(Into::into)
            } else if source.kind == DecodeKind::SoftPreview {
                soft_preview(&source.image.bytes).map_err(Into::into)
            } else if source.kind == DecodeKind::Sticker {
                crate::components::message_bubble::decode_sticker(&source.image.bytes)
                    .map_err(Into::into)
            } else {
                source.image.to_image_data(renderer).map_err(Into::into)
            }
        }
    }
}

impl std::ops::Deref for RetainedImage {
    type Target = Image;

    fn deref(&self) -> &Image {
        &self.0.image
    }
}

impl RetainedImage {
    pub(crate) fn decoded(&self, sticker: bool, cx: &App) -> Option<Arc<RenderImage>> {
        self.0
            .assets
            .borrow()
            .get(&DecodeKind::original(sticker))?
            .read(cx)
            .output
            .clone()
    }

    pub(crate) fn new(image: Image) -> Self {
        Self(Rc::new(Inner {
            image: Arc::new(image),
            pixel_bytes: Cell::new(0),
            charged: Cell::new(0),
            assets: RefCell::new(HashMap::new()),
        }))
    }

    /// Charged on the next cache admission, outside the animation loop.
    /// An encoded sticker may occupy only kilobytes while its composited
    /// frames retain tens of megabytes of pixels.
    pub(crate) fn cache_cost(&self) -> usize {
        self.bytes.len().saturating_add(self.0.pixel_bytes.get())
    }

    pub(crate) fn source(&self, sticker: bool) -> ImageSource {
        self.render_source(DecodeKind::original(sticker))
    }

    pub(crate) fn preview_source(&self, blurred: bool) -> ImageSource {
        self.render_source(if blurred {
            DecodeKind::SoftPreview
        } else {
            DecodeKind::Original
        })
    }

    pub(crate) fn tile_source(&self, gallery: bool) -> ImageSource {
        let bytes = &self.0.image.bytes;
        if bytes.starts_with(&[0xff, 0xd8])
            && bytes.len() > if gallery { 32 * 1024 } else { 128 * 1024 }
        {
            self.render_source(if gallery {
                DecodeKind::Gallery
            } else {
                DecodeKind::Timeline
            })
        } else {
            self.source(false)
        }
    }

    /// A card's small picture, decoded no larger than a gallery tile: a peer
    /// chose its dimensions, and few bytes can declare a great many pixels.
    pub(crate) fn card_source(&self) -> ImageSource {
        self.render_source(DecodeKind::Gallery)
    }

    /// A link's picture over the width of its bubble, reduced like a photo.
    pub(crate) fn link_source(&self) -> ImageSource {
        self.render_source(DecodeKind::Timeline)
    }

    /// The picture beside a quoted message: one still, reduced, and refused
    /// where it asks for too much memory.
    pub(crate) fn quote_source(&self) -> ImageSource {
        self.render_source(DecodeKind::Quote)
    }

    /// The top of a document's page, cut for a box of this size.
    pub(crate) fn page_source(&self, width: Pixels, height: Pixels) -> ImageSource {
        let shape = f32::from(width) / f32::from(height).max(1.0) * 1000.0;
        self.render_source(DecodeKind::Page(shape.round().max(1.0) as u32))
    }

    /// An emoji strike resampled for `size` on the screen it is painted on.
    pub(crate) fn emoji_source(&self, size: Pixels) -> ImageSource {
        let owner = self.clone();
        ImageSource::from(move |window: &mut gpui::Window, cx: &mut App| {
            let edge = (f32::from(size) * window.scale_factor()).round().max(1.0) as u32;
            let kind = if edge < EMOJI_STRIKE {
                DecodeKind::Emoji(edge)
            } else {
                DecodeKind::Original
            };
            match owner.render_source(kind) {
                ImageSource::Custom(load) => load(window, cx),
                _ => None,
            }
        })
    }

    fn render_source(&self, kind: DecodeKind) -> ImageSource {
        let owner = self.clone();
        ImageSource::from(move |window: &mut gpui::Window, cx: &mut App| {
            let asset = owner
                .0
                .assets
                .borrow_mut()
                .entry(kind)
                .or_insert_with(|| {
                    let key = (owner.id, kind);
                    if let Some(asset) = cx
                        .default_global::<Assets>()
                        .0
                        .get(&key)
                        .and_then(WeakEntity::upgrade)
                    {
                        return asset;
                    }
                    let asset = cx.new(|cx| {
                        cx.on_release(|asset: &mut Decoded, cx| {
                            let source = asset.source.clone();
                            let output = asset.output.clone();
                            cx.defer(move |cx| {
                                let key = (source.image.id, source.kind);
                                let assets = cx.default_global::<Assets>();
                                // A new owner may acquire this content between
                                // release and this deferred retirement.
                                if assets.0.get(&key).and_then(WeakEntity::upgrade).is_some() {
                                    return;
                                }
                                assets.0.remove(&key);
                                cx.remove_asset::<Decoder>(&source);
                                if let Some(output) = output {
                                    cx.drop_image(output, None);
                                }
                            });
                        })
                        .detach();
                        Decoded {
                            source: Source {
                                image: owner.0.image.clone(),
                                kind,
                            },
                            output: None,
                        }
                    });
                    cx.default_global::<Assets>()
                        .0
                        .insert(key, asset.downgrade());
                    asset
                })
                .clone();

            // A cached paint can retain atlas coordinates without retaining its
            // ImageSource. Keep the asset with that element state as well.
            window.with_global_id(
                ElementId::NamedInteger(
                    if kind == DecodeKind::Timeline {
                        "timeline-photo"
                    } else if kind == DecodeKind::Gallery {
                        "gallery-photo"
                    } else if kind == DecodeKind::SoftPreview {
                        "soft-preview-asset"
                    } else if kind == DecodeKind::Quote {
                        "quote-asset"
                    } else if kind == DecodeKind::Sticker {
                        "sticker-asset"
                    } else if matches!(kind, DecodeKind::Emoji(_)) {
                        "emoji-asset"
                    } else if matches!(kind, DecodeKind::Page(_)) {
                        "page-asset"
                    } else {
                        "image-asset"
                    }
                    .into(),
                    owner.id,
                ),
                |id, window| {
                    window.with_element_state(id, |_: Option<Entity<Decoded>>, _| {
                        ((), asset.clone())
                    });
                },
            );
            // The element lease above keeps this texture resident across paints.
            // An owner may use several resolutions and may acquire an
            // already decoded texture through the content cache.
            let bit = kind.bit();
            let charge = |image: &RenderImage| {
                let seen = owner.0.charged.get();
                if seen & bit == 0 {
                    let bytes = (0..image.frame_count())
                        .filter_map(|i| image.as_bytes(i))
                        .fold(0usize, |total, frame| total.saturating_add(frame.len()));
                    owner
                        .0
                        .pixel_bytes
                        .set(owner.0.pixel_bytes.get().saturating_add(bytes));
                    owner.0.charged.set(seen | bit);
                }
            };
            if let Some(image) = &asset.read(cx).output {
                charge(image);
                return Some(Ok(image.clone()));
            }
            asset.update(cx, |asset, cx| {
                let output = window.use_asset::<Decoder>(&asset.source, cx);
                if let Some(Ok(image)) = &output {
                    charge(image);
                    if asset
                        .output
                        .as_ref()
                        .is_none_or(|held| !Arc::ptr_eq(held, image))
                    {
                        asset.output = Some(image.clone());
                    }
                }
                output
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, img,
    };

    struct View(Option<ImageSource>);

    impl Render for View {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .children(self.0.clone().map(|source| img(source).size_full()))
        }
    }

    #[test]
    fn a_page_is_cut_from_its_top_and_never_past_its_edges() {
        // A tall page keeps its width, a wide one its height.
        assert_eq!(page_crop(300, 424, 2000), (0, 0, 300, 150));
        assert_eq!(page_crop(400, 100, 2000), (100, 0, 200, 100));
        assert_eq!(page_crop(1, 1, 2000), (0, 0, 1, 1));
        assert_eq!(page_crop(1, 4096, 1), (0, 0, 1, 1000));

        let page = image::RgbImage::from_fn(200, 283, |_, y| {
            image::Rgb(if y < 100 { [255, 0, 0] } else { [0, 0, 255] })
        });
        let mut png = Vec::new();
        page.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let top = page_top(&png, 2000).unwrap();
        let size = top.size(0);
        assert_eq!((size.width.0, size.height.0), (200, 100));
        // BGRA: red everywhere, and nothing from under the fold.
        let pixels = top.as_bytes(0).unwrap();
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p == &[0, 0, 255, 255])
        );
        assert!(is_page(&png));
        assert!(!is_page(b"no picture"));
        assert!(page_top(b"no picture", 2000).is_err());
    }

    #[test]
    fn preview_is_bounded_soft_and_does_not_change_the_original() {
        let source = image::RgbaImage::from_fn(128, 64, |x, _| {
            if x < 64 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            }
        });
        let mut data = std::io::Cursor::new(Vec::new());
        source.write_to(&mut data, image::ImageFormat::Png).unwrap();
        let bytes = data.into_inner();
        let preview = soft_preview(&bytes).unwrap();
        let pixels = preview.as_bytes(0).unwrap();
        assert_eq!(pixels.len(), 48 * 24 * 4);
        assert!(pixels[23 * 4] > 0 && pixels[23 * 4 + 2] > 0);
        assert_eq!(
            image::load_from_memory(&bytes).unwrap().into_rgba8(),
            source
        );
        assert!(soft_preview(b"invalid").is_err());
    }

    #[test]
    fn a_quote_picture_is_reduced_and_a_bad_one_is_refused() {
        let encode = |width, height| {
            let mut data = std::io::Cursor::new(Vec::new());
            image::RgbImage::new(width, height)
                .write_to(&mut data, image::ImageFormat::Jpeg)
                .unwrap();
            data.into_inner()
        };
        let size = |bytes: &[u8]| {
            let size = quote_picture(bytes).unwrap().size(0);
            (u32::from(size.width), u32::from(size.height))
        };
        assert_eq!(size(&encode(1920, 960)), (192, 96));
        assert_eq!(size(&encode(72, 40)), (72, 40), "never enlarged");

        let mut huge = encode(72, 40);
        // The size in the frame header, made 60000 by 60000.
        let at = huge
            .windows(2)
            .position(|pair| pair == [0xff, 0xc0])
            .unwrap();
        huge[at + 5..at + 9].copy_from_slice(&[0xea, 0x60, 0xea, 0x60]);
        assert!(quote_picture(&huge).is_err());
        assert!(quote_picture(&[0xff, 0xd8, 0xff, 0xe0, 1, 2]).is_err());
        assert!(quote_picture(b"").is_err());
    }

    #[test]
    fn reduced_photo_preserves_aspect_and_full_source() {
        let input = include_bytes!("../assets/wallpapers/lagoon-fold.jpg");
        let dimensions = image::ImageReader::new(std::io::Cursor::new(input))
            .with_guessed_format()
            .unwrap()
            .into_dimensions()
            .unwrap();
        assert!(dimensions.0 > 768);
        for edge in [384, 768] {
            let photo = scaled_photo(input, edge).unwrap();
            let size = photo.size(0);
            let width = u32::from(size.width);
            let height = u32::from(size.height);
            assert_eq!(width, edge);
            assert!((height * dimensions.0).abs_diff(width * dimensions.1) <= dimensions.0);
        }
    }

    #[test]
    fn a_small_emoji_averages_the_whole_strike_and_keeps_its_edge_clean() {
        // One white column in four, and nothing at all in the right half.
        let strike = image::RgbaImage::from_fn(136, 128, |x, _| {
            if x >= 68 {
                image::Rgba([0, 0, 0, 0])
            } else if x % 4 == 0 {
                image::Rgba([255, 255, 255, 255])
            } else {
                image::Rgba([0, 0, 0, 255])
            }
        });
        let mut data = std::io::Cursor::new(Vec::new());
        strike.write_to(&mut data, image::ImageFormat::Png).unwrap();
        let small = scaled_emoji(&data.into_inner(), 17).unwrap();
        assert_eq!(u32::from(small.size(0).width), 17);
        assert_eq!(u32::from(small.size(0).height), 17);
        let pixels = small.as_bytes(0).unwrap();
        let at = |x: usize| &pixels[(8 * 17 + x) * 4..][..4];
        assert!((54..=74).contains(&at(3)[0]), "a quarter grey: {:?}", at(3));
        assert_eq!(at(3)[3], 255);
        assert_eq!(at(14)[3], 0);

        // White next to nothing stays white, however thin it gets.
        let half = image::RgbaImage::from_fn(136, 136, |x, _| {
            image::Rgba(if x < 60 { [255; 4] } else { [0; 4] })
        });
        let mut data = std::io::Cursor::new(Vec::new());
        half.write_to(&mut data, image::ImageFormat::Png).unwrap();
        let small = scaled_emoji(&data.into_inner(), 17).unwrap();
        for pixel in small.as_bytes(0).unwrap().as_chunks::<4>().0 {
            assert!(pixel[3] == 0 || pixel[0] >= 254, "{pixel:?}");
        }
    }

    fn image(index: u8) -> RetainedImage {
        image_with_format(index, false)
    }

    fn image_with_format(index: u8, sticker: bool) -> RetainedImage {
        let pixels = image::RgbaImage::from_pixel(1024, 1024, image::Rgba([index, 7, 11, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(pixels)
            .write_to(
                &mut bytes,
                if sticker {
                    image::ImageFormat::WebP
                } else {
                    image::ImageFormat::Png
                },
            )
            .unwrap();
        RetainedImage::new(Image::from_bytes(
            if sticker {
                gpui::ImageFormat::Webp
            } else {
                gpui::ImageFormat::Png
            },
            bytes.into_inner(),
        ))
    }

    #[gpui::test]
    fn eviction_waits_for_visible_elements_and_reopening_uses_the_same_decode(
        cx: &mut TestAppContext,
    ) {
        let owner = image(1);
        let source = owner.source(false);
        let handle = cx.open_window(gpui::size(gpui::px(40.), gpui::px(40.)), |_, _| {
            View(Some(source))
        });
        let mut window = gpui::VisualTestContext::from_window(handle.into(), cx);
        window.run_until_parked();
        let decoded = window.read(|cx| {
            owner.0.assets.borrow()[&DecodeKind::Original]
                .read(cx)
                .output
                .clone()
                .unwrap()
        });
        let weak = Arc::downgrade(&decoded);
        let mut probe = RenderImage::new(smallvec::smallvec![image::Frame::new(
            image::RgbaImage::new(1, 1)
        )]);
        probe.id = decoded.id;
        let source = Source {
            image: owner.0.image.clone(),
            kind: DecodeKind::Original,
        };
        drop(decoded);

        // Closing while still cached must neither remove nor decode it again.
        handle
            .update(&mut window, |view, _, cx| {
                view.0 = None;
                cx.notify();
            })
            .unwrap();
        window.run_until_parked();
        handle
            .update(&mut window, |view, _, cx| {
                view.0 = Some(owner.source(false));
                cx.notify();
            })
            .unwrap();
        window.run_until_parked();
        assert!(window.read(|cx| {
            Arc::ptr_eq(
                &weak.upgrade().unwrap(),
                owner.0.assets.borrow()[&DecodeKind::Original]
                    .read(cx)
                    .output
                    .as_ref()
                    .unwrap(),
            )
        }));

        // The cache evicts it while a surface still paints it.
        drop(owner);
        window.run_until_parked();
        assert!(weak.upgrade().is_some());
        assert!(window.read(|cx| cx.has_asset::<Decoder>(&source)));
        assert!(window.update(|window, _| window.has_image_atlas_entry(&probe)));

        handle
            .update(&mut window, |view, _, cx| {
                view.0 = None;
                cx.notify();
            })
            .unwrap();
        window.run_until_parked();
        window.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        window.run_until_parked();
        assert!(!window.read(|cx| cx.has_asset::<Decoder>(&source)));
        assert!(
            weak.upgrade().is_none(),
            "the decoded pixels have no remaining owner"
        );
        assert!(!window.update(|window, _| window.has_image_atlas_entry(&probe)));
    }

    #[gpui::test]
    fn closing_before_decode_finishes_does_not_repopulate_the_asset_cache(cx: &mut TestAppContext) {
        let owner = image(2);
        let source = Source {
            image: owner.0.image.clone(),
            kind: DecodeKind::Original,
        };
        let handle = cx.open_window(gpui::size(gpui::px(40.), gpui::px(40.)), |_, _| {
            View(Some(owner.source(false)))
        });
        let mut window = gpui::VisualTestContext::from_window(handle.into(), cx);
        // Start drawing without pumping the background executor to completion.
        window.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        assert!(window.read(|cx| cx.has_asset::<Decoder>(&source)));
        assert!(window.read(|cx| owner.decoded(false, cx).is_none()));
        drop(owner);
        handle
            .update(&mut window, |view, _, cx| {
                view.0 = None;
                cx.notify();
            })
            .unwrap();
        window.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        window.run_until_parked();
        assert!(!window.read(|cx| cx.has_asset::<Decoder>(&source)));
    }

    #[gpui::test]
    fn cached_paint_keeps_pixels_and_atlas_until_the_surface_repaints(cx: &mut TestAppContext) {
        struct Pane {
            source: Option<ImageSource>,
            renders: usize,
        }
        impl Render for Pane {
            fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
                self.renders += 1;
                div()
                    .size_full()
                    .children(self.source.clone().map(|source| img(source).size_full()))
            }
        }
        struct Root(Entity<Pane>);
        impl Render for Root {
            fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
                self.0
                    .clone()
                    .cached(gpui::StyleRefinement::default().size_full())
            }
        }
        let owner = image(3);
        let handle = cx.open_window(gpui::size(gpui::px(40.), gpui::px(40.)), |_, cx| {
            Root(cx.new(|_| Pane {
                source: Some(owner.source(false)),
                renders: 0,
            }))
        });
        cx.run_until_parked();
        let decoded = cx.read(|cx| owner.decoded(false, cx).unwrap());
        let weak = Arc::downgrade(&decoded);
        let mut probe = RenderImage::new(smallvec::smallvec![image::Frame::new(
            image::RgbaImage::new(1, 1)
        )]);
        probe.id = decoded.id;
        drop(decoded);
        drop(owner);
        let renders = handle
            .update(cx, |root, _, cx| {
                let renders = root.0.read(cx).renders;
                root.0.update(cx, |pane, _| pane.source = None);
                cx.notify();
                renders
            })
            .unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |root, window, cx| {
                assert_eq!(
                    root.0.read(cx).renders,
                    renders,
                    "cached paint must be reused"
                );
                assert!(weak.upgrade().is_some());
                assert!(window.has_image_atlas_entry(&probe));
                root.0.update(cx, |_, cx| cx.notify());
            })
            .unwrap();
        cx.run_until_parked();
        handle.update(cx, |_, _, _| {}).unwrap();
        handle
            .update(cx, |_, window, _| {
                assert!(weak.upgrade().is_none());
                assert!(!window.has_image_atlas_entry(&probe));
            })
            .unwrap();
    }

    #[gpui::test]
    fn a_shared_image_survives_another_window_closing(cx: &mut TestAppContext) {
        let owner = image(4);
        let windows: Vec<_> = (0..2)
            .map(|_| {
                cx.open_window(gpui::size(gpui::px(40.), gpui::px(40.)), |_, _| {
                    View(Some(owner.source(false)))
                })
            })
            .collect();
        cx.run_until_parked();
        let decoded = cx.read(|cx| owner.decoded(false, cx).unwrap());
        let weak = Arc::downgrade(&decoded);
        let mut probe = RenderImage::new(smallvec::smallvec![image::Frame::new(
            image::RgbaImage::new(1, 1)
        )]);
        probe.id = decoded.id;
        drop(decoded);
        drop(owner);
        windows[0]
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();
        windows[1]
            .update(cx, |view, window, cx| {
                assert!(weak.upgrade().is_some());
                assert!(window.has_image_atlas_entry(&probe));
                view.0 = None;
                cx.notify();
            })
            .unwrap();
        cx.run_until_parked();
        windows[1].update(cx, |_, _, _| {}).unwrap();
        windows[1]
            .update(cx, |_, window, _| {
                assert!(weak.upgrade().is_none());
                assert!(!window.has_image_atlas_entry(&probe));
            })
            .unwrap();
    }

    #[gpui::test]
    fn independently_constructed_identical_images_share_retirement(cx: &mut TestAppContext) {
        for sticker in [false, true] {
            let first = image_with_format(5, sticker);
            let second = RetainedImage::new(Image::from_bytes(first.format, first.bytes.clone()));
            assert!(!Rc::ptr_eq(&first.0, &second.0));
            assert_eq!(first.id, second.id);
            let windows: Vec<_> = [&first, &second]
                .into_iter()
                .map(|owner| {
                    cx.open_window(gpui::size(gpui::px(40.), gpui::px(40.)), |_, _| {
                        View(Some(owner.source(sticker)))
                    })
                })
                .collect();
            cx.run_until_parked();
            let decoded = cx.read(|cx| first.decoded(sticker, cx).unwrap());
            assert!(cx.read(|cx| Arc::ptr_eq(&decoded, &second.decoded(sticker, cx).unwrap())));
            let weak = Arc::downgrade(&decoded);
            let source = Source {
                image: first.0.image.clone(),
                kind: DecodeKind::original(sticker),
            };
            let mut probe = RenderImage::new(smallvec::smallvec![image::Frame::new(
                image::RgbaImage::new(1, 1)
            )]);
            probe.id = decoded.id;
            drop(decoded);
            drop(first);
            windows[0]
                .update(cx, |_, window, _| window.remove_window())
                .unwrap();
            cx.run_until_parked();
            windows[1]
                .update(cx, |_, window, cx| {
                    assert!(
                        cx.has_asset::<Decoder>(&source),
                        "another message still owns this decode"
                    );
                    assert!(window.has_image_atlas_entry(&probe));
                })
                .unwrap();
            drop(second);
            windows[1]
                .update(cx, |_, window, _| window.remove_window())
                .unwrap();
            cx.run_until_parked();
            cx.update(|cx| {
                assert!(!cx.has_asset::<Decoder>(&source));
                assert!(weak.upgrade().is_none());
                assert!(cx.default_global::<Assets>().0.is_empty());
            });
        }
    }

    /// Reproducible native diagnostic, kept out of the ordinary test run.
    /// The legacy arm uses the same decoder without an owner, matching GPUI's
    /// global asset retention before this change. RSS/PSS are observations;
    /// live pixel bytes are counted through weak references to actual outputs.
    #[cfg(target_os = "linux")]
    #[gpui::test]
    #[ignore]
    fn synthetic_image_lifecycle_report(cx: &mut TestAppContext) {
        fn snapshot() -> String {
            let memory = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
            let memory = memory
                .lines()
                .filter(|line| line.starts_with("Rss:") || line.starts_with("Pss:"))
                .collect::<Vec<_>>()
                .join(" ");
            let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
            let fields: Vec<_> = stat
                .rsplit_once(')')
                .unwrap()
                .1
                .split_whitespace()
                .collect();
            format!(
                "{memory} cpu_ticks={}",
                fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap()
            )
        }
        let handle = cx.open_window(gpui::size(gpui::px(40.), gpui::px(40.)), |_, _| View(None));
        let mut window = gpui::VisualTestContext::from_window(handle.into(), cx);
        let arms = match std::env::var("VELO_IMAGE_PROFILE_MODE").as_deref() {
            Ok("legacy") => vec![true],
            Ok("owned") => vec![false],
            _ => vec![true, false],
        };
        for legacy in arms {
            let mut cache = std::collections::VecDeque::new();
            let mut sources = Vec::new();
            let mut outputs = Vec::new();
            println!("legacy={legacy} begin {}", snapshot());
            for index in 0..80 {
                let owner = image(index);
                let source = Source {
                    image: owner.0.image.clone(),
                    kind: DecodeKind::Original,
                };
                let drawn = if legacy {
                    let source = source.clone();
                    ImageSource::from(move |window: &mut Window, cx: &mut App| {
                        window.use_asset::<Decoder>(&source, cx)
                    })
                } else {
                    owner.source(false)
                };
                handle
                    .update(&mut window, |view, _, cx| {
                        view.0 = Some(drawn);
                        cx.notify();
                    })
                    .unwrap();
                window.run_until_parked();
                let output =
                    window.update(|_, cx| cx.fetch_asset::<Decoder>(&source).unwrap().unwrap());
                outputs.push(Arc::downgrade(&output));
                sources.push(source);
                cache.push_back(owner);
                if cache.len() > 50 {
                    cache.pop_front();
                }
            }
            let live = || {
                outputs
                    .iter()
                    .filter_map(std::sync::Weak::upgrade)
                    .map(|output| output.as_bytes(0).unwrap().len())
                    .sum::<usize>()
            };
            window.run_until_parked();
            window.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            window.run_until_parked();
            println!(
                "legacy={legacy} after_80 live_pixels={} {}",
                live(),
                snapshot()
            );
            assert_eq!(live(), if legacy { 80 } else { 50 } * 1024 * 1024 * 4);
            println!("legacy={legacy} before_redraw {}", snapshot());
            for _ in 0..10_000 {
                window.update(|window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                });
            }
            println!("legacy={legacy} after_redraw {}", snapshot());
            cache.clear();
            handle
                .update(&mut window, |view, _, cx| {
                    view.0 = None;
                    cx.notify();
                })
                .unwrap();
            window.run_until_parked();
            window.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            window.run_until_parked();
            println!(
                "legacy={legacy} after_close live_pixels={} {}",
                live(),
                snapshot()
            );
            assert_eq!(live(), if legacy { 80 } else { 0 } * 1024 * 1024 * 4);
            // Release the intentionally retained baseline before the next arm.
            window.update(|_, cx| {
                for source in sources {
                    cx.remove_asset::<Decoder>(&source);
                }
            });
            window.run_until_parked();
        }
    }
}
