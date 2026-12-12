//! What happens to a photo between choosing it and sending it: a turn, a
//! crop to a shape, and the size it goes out at.
//!
//! WhatsApp sends photos at one of two sizes. *Standard* is about 1600
//! pixels on the long edge, small and quick; *HD* keeps up to 4096. A photo
//! already inside the limit, untouched, goes exactly as it was picked: no
//! re-encoding, so nothing is lost that did not have to be.
//!
//! Pure functions over bytes, so they run off the UI thread and are tested
//! without a window.

use std::io::Cursor;

use image::{DynamicImage, GenericImageView as _, ImageDecoder as _};

/// The size a photo is sent at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PhotoQuality {
    /// About 1600 pixels on the long edge: what WhatsApp sends by default.
    #[default]
    Standard,
    /// Up to 4096 pixels on the long edge.
    Hd,
}

impl PhotoQuality {
    fn long_edge(self) -> u32 {
        match self {
            Self::Standard => 1600,
            Self::Hd => 4096,
        }
    }

    fn jpeg_quality(self) -> u8 {
        match self {
            Self::Standard => 82,
            Self::Hd => 92,
        }
    }
}

/// A crop to a fixed shape, centred.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CropShape {
    #[default]
    Original,
    Square,
    /// 4:5, the tall shape phones post in.
    Portrait,
    /// 16:9.
    Wide,
}

impl CropShape {
    pub const ALL: [Self; 4] = [Self::Original, Self::Square, Self::Portrait, Self::Wide];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => crate::tr!(AttachOriginal),
            Self::Square => crate::tr!(AttachSquare),
            Self::Portrait => "4:5",
            Self::Wide => "16:9",
        }
    }

    /// Width over height, where the shape fixes one.
    fn ratio(self) -> Option<f64> {
        match self {
            Self::Original => None,
            Self::Square => Some(1.0),
            Self::Portrait => Some(4.0 / 5.0),
            Self::Wide => Some(16.0 / 9.0),
        }
    }
}

/// The edits on one photo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhotoEdit {
    /// Quarter turns clockwise, 0 to 3.
    pub turns: u8,
    pub crop: CropShape,
}

impl PhotoEdit {
    pub fn is_identity(self) -> bool {
        self.turns.is_multiple_of(4) && self.crop == CropShape::Original
    }

    pub fn rotated(self) -> Self {
        Self {
            turns: (self.turns + 1) % 4,
            ..self
        }
    }
}

/// Decode, upright according to the camera's orientation tag.
fn decode(bytes: &[u8]) -> Result<DynamicImage, String> {
    let mut decoder = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?
        .into_decoder()
        .map_err(|error| error.to_string())?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|error| error.to_string())?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// Apply turns and crop.
fn transform(mut picture: DynamicImage, edit: PhotoEdit) -> DynamicImage {
    picture = match edit.turns % 4 {
        1 => picture.rotate90(),
        2 => picture.rotate180(),
        3 => picture.rotate270(),
        _ => picture,
    };
    if let Some(ratio) = edit.crop.ratio() {
        let (width, height) = picture.dimensions();
        let current = f64::from(width) / f64::from(height.max(1));
        let (crop_width, crop_height) = if current > ratio {
            (((f64::from(height) * ratio).round() as u32).max(1), height)
        } else {
            (width, ((f64::from(width) / ratio).round() as u32).max(1))
        };
        let x = (width - crop_width.min(width)) / 2;
        let y = (height - crop_height.min(height)) / 2;
        picture = picture.crop_imm(x, y, crop_width.min(width), crop_height.min(height));
    }
    picture
}

fn fit(picture: DynamicImage, long_edge: u32) -> DynamicImage {
    let (width, height) = picture.dimensions();
    if width.max(height) <= long_edge {
        picture
    } else {
        picture.resize(long_edge, long_edge, image::imageops::FilterType::Lanczos3)
    }
}

fn jpeg(picture: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    // JPEG has no transparency: what was see-through becomes white, the way
    // WhatsApp's own apps flatten a PNG.
    let rgba = picture.to_rgba8();
    let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
    for (out, pixel) in rgb.pixels_mut().zip(rgba.pixels()) {
        let alpha = u16::from(pixel[3]);
        let over = |channel: u8| ((u16::from(channel) * alpha + 255 * (255 - alpha)) / 255) as u8;
        *out = image::Rgb([over(pixel[0]), over(pixel[1]), over(pixel[2])]);
    }
    let mut bytes = Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality)
        .encode_image(&rgb)
        .map_err(|error| error.to_string())?;
    Ok(bytes.into_inner())
}

/// What to send for a photo: `None` when the bytes as picked are already
/// right, otherwise a JPEG with the edits and the size applied.
///
/// # Errors
///
/// The photo could not be decoded or encoded.
pub fn prepare(
    bytes: &[u8],
    edit: PhotoEdit,
    quality: PhotoQuality,
) -> Result<Option<Vec<u8>>, String> {
    let (width, height) = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?
        .into_dimensions()
        .map_err(|error| error.to_string())?;
    let inside = width.max(height) <= quality.long_edge();
    // A standard photo should also be small: a huge file under the pixel
    // limit (an uncompressed PNG screenshot) is worth recompressing.
    let light = quality == PhotoQuality::Hd || bytes.len() <= 1_500_000;
    if edit.is_identity() && inside && light {
        return Ok(None);
    }
    let picture = transform(decode(bytes)?, edit);
    jpeg(&fit(picture, quality.long_edge()), quality.jpeg_quality()).map(Some)
}

/// A preview of the edited photo, small enough to redraw at once.
///
/// # Errors
///
/// The photo could not be decoded or encoded.
pub fn preview(bytes: &[u8], edit: PhotoEdit) -> Result<Vec<u8>, String> {
    let picture = decode(bytes)?;
    let picture = picture.thumbnail(1280, 1280);
    jpeg(&transform(picture, edit), 85)
}

/// Bounded list preview. Decode on the background executor.
pub(crate) fn thumbnail(bytes: &[u8]) -> Result<Vec<u8>, String> {
    jpeg(&decode(bytes)?.thumbnail(128, 128), 80)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let picture = image::RgbaImage::from_pixel(width, height, image::Rgba([10, 120, 200, 255]));
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(picture)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    fn dimensions(bytes: &[u8]) -> (u32, u32) {
        image::load_from_memory(bytes).unwrap().dimensions()
    }

    #[test]
    fn a_small_untouched_photo_goes_as_picked() {
        let original = png(800, 600);
        assert_eq!(
            prepare(&original, PhotoEdit::default(), PhotoQuality::Standard).unwrap(),
            None
        );
        assert_eq!(
            prepare(&original, PhotoEdit::default(), PhotoQuality::Hd).unwrap(),
            None
        );
    }

    #[test]
    fn standard_fits_the_long_edge_and_hd_keeps_more() {
        let original = png(3000, 2000);
        let standard = prepare(&original, PhotoEdit::default(), PhotoQuality::Standard)
            .unwrap()
            .unwrap();
        assert_eq!(dimensions(&standard), (1600, 1067));
        assert_eq!(
            prepare(&original, PhotoEdit::default(), PhotoQuality::Hd).unwrap(),
            None,
            "inside HD's limit and untouched"
        );
    }

    #[test]
    fn a_turn_swaps_the_sides_and_a_square_crop_is_square() {
        let original = png(400, 200);
        let turned = PhotoEdit::default().rotated();
        let sent = prepare(&original, turned, PhotoQuality::Hd)
            .unwrap()
            .unwrap();
        assert_eq!(dimensions(&sent), (200, 400));
        let square = PhotoEdit {
            crop: CropShape::Square,
            ..PhotoEdit::default()
        };
        let sent = prepare(&original, square, PhotoQuality::Hd)
            .unwrap()
            .unwrap();
        assert_eq!(dimensions(&sent), (200, 200));
        let wide = PhotoEdit {
            crop: CropShape::Wide,
            ..PhotoEdit::default()
        };
        let sent = prepare(&png(400, 400), wide, PhotoQuality::Hd)
            .unwrap()
            .unwrap();
        assert_eq!(dimensions(&sent), (400, 225));
    }

    #[test]
    fn four_turns_are_no_turn() {
        let mut edit = PhotoEdit::default();
        for _ in 0..4 {
            edit = edit.rotated();
        }
        assert!(edit.is_identity());
    }
}
