//! Noto Color Emoji's original bitmap strikes. The index follows emoji.json
//! order and points into the unmodified OFL font. Only painted glyphs decode.
use crate::retained_image::RetainedImage;
use gpui::StyledImage as _;
use gpui::{Image, ImageFormat, IntoElement, ObjectFit, Pixels, Styled, img};
use std::{cell::RefCell, collections::VecDeque};

const FONT: &[u8] = include_bytes!("../../assets/fonts/noto-emoji/NotoColorEmoji.ttf");
const INDEX: &[u8] = include_bytes!("../../assets/fonts/noto-emoji/NotoColorEmoji.idx");
const CAPACITY: usize = 96;
thread_local! {
 static CACHE: RefCell<VecDeque<(usize,RetainedImage)>>=const { RefCell::new(VecDeque::new()) };
}

fn bitmap(index: usize) -> Option<&'static [u8]> {
    let start = index.checked_mul(8)?;
    let record = INDEX.get(start..)?.first_chunk::<8>()?;
    let (offset, len) = record.split_at(4);
    let offset = u32::from_le_bytes(offset.try_into().ok()?) as usize;
    let len = u32::from_le_bytes(len.try_into().ok()?) as usize;
    FONT.get(offset..offset.checked_add(len)?)
}

pub(super) fn glyph(index: usize, size: Pixels) -> impl IntoElement + use<> {
    let image = CACHE.with_borrow_mut(|cache| {
        let image = cache
            .iter()
            .position(|(i, _)| *i == index)
            .and_then(|p| cache.remove(p))
            .map(|(_, image)| image)
            .unwrap_or_else(|| {
                RetainedImage::new(Image::from_bytes(
                    ImageFormat::Png,
                    bitmap(index).expect("bundled glyph index").to_vec(),
                ))
            });
        cache.push_front((index, image.clone()));
        cache.truncate(CAPACITY);
        image
    });
    img(image.emoji_source(size))
        .size(size)
        .object_fit(ObjectFit::Contain)
}

pub(crate) fn symbol(text: &str, size: Pixels) -> gpui::AnyElement {
    use gpui::ParentElement as _;
    if let Some(index) = super::emoji_grid::glyph_index(text) {
        glyph(index, size).into_any_element()
    } else {
        gpui::div()
            .text_size(size)
            .child(text.to_owned())
            .into_any_element()
    }
}

#[test]
fn all_keyboard_sequences_have_a_valid_bitmap() {
    assert_eq!(INDEX.len(), 3963 * 8);
    for index in 0..3963 {
        let bytes = bitmap(index).unwrap();
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(bytes.ends_with(b"IEND\xaeB`\x82"));
    }
    assert_eq!(bitmap(3963), None);
}
