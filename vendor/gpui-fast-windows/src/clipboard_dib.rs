/// Velo: a picture as CF_DIB, the format every Windows program can paste.
///
/// Paint, Word and many others look for a bitmap and never for "PNG" or
/// "JFIF". Windows makes CF_BITMAP and CF_DIBV5 from this one by itself.
/// 24 bits, because what the fourth byte means is not agreed on: clear parts
/// are laid on white.
pub(crate) fn dib(picture: &image::DynamicImage) -> Option<Vec<u8>> {
    const HEADER: usize = 40;
    let (width, height) = (picture.width(), picture.height());
    let row = (width as usize)
        .checked_mul(3)?
        .checked_next_multiple_of(4)?;
    let size = row.checked_mul(height as usize)?;
    if size == 0 {
        return None;
    }

    let mut out = Vec::with_capacity(HEADER.checked_add(size)?);
    out.extend_from_slice(&(HEADER as u32).to_le_bytes());
    out.extend_from_slice(&i32::try_from(width).ok()?.to_le_bytes());
    // A positive height: the rows go from the bottom up.
    out.extend_from_slice(&i32::try_from(height).ok()?.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&24u16.to_le_bytes()); // bits for a pixel
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&u32::try_from(size).ok()?.to_le_bytes());
    out.extend_from_slice(&[0; 16]); // resolution and palette

    let pixels = picture.to_rgba8();
    for line in pixels.rows().rev() {
        let start = out.len();
        for pixel in line {
            let [r, g, b, a] = pixel.0;
            let on_white = |c: u8| {
                ((u32::from(c) * u32::from(a) + 255 * (255 - u32::from(a)) + 127) / 255) as u8
            };
            out.extend_from_slice(&[on_white(b), on_white(g), on_white(r)]);
        }
        out.resize(start + row, 0);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_go_from_the_bottom_up_and_clear_parts_are_white() {
        let mut picture = image::RgbaImage::new(1, 2);
        picture.put_pixel(0, 0, image::Rgba([10, 20, 30, 255]));
        picture.put_pixel(0, 1, image::Rgba([0, 0, 0, 0]));
        let out = dib(&picture.into()).unwrap();
        assert_eq!(out[..4], 40u32.to_le_bytes());
        assert_eq!(out[4..8], 1i32.to_le_bytes());
        assert_eq!(out[8..12], 2i32.to_le_bytes());
        assert_eq!(out[40..], [255, 255, 255, 0, 30, 20, 10, 0]);
    }

    #[test]
    fn a_picture_comes_back_the_same() {
        let picture =
            image::RgbImage::from_fn(5, 3, |x, y| image::Rgb([x as u8 * 50, y as u8 * 80, 7]));
        let out = dib(&picture.clone().into()).unwrap();
        let bmp = super::super::convert_dib_to_bmp(&out).unwrap();
        let back = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp).unwrap();
        assert_eq!(back.to_rgb8(), picture);
    }

    #[test]
    fn an_empty_picture_has_no_bitmap() {
        assert!(dib(&image::RgbImage::new(0, 4).into()).is_none());
    }
}
