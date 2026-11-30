//! Velo's own sticker packs, built into the app: Hinglish, English and memes.
//!
//! Original text stickers made for Velo (`scripts`-style generator in the
//! release notes), 512×512 WebP as WhatsApp wants them, so they send as real
//! stickers and look the same on every phone. `index.txt` beside them names
//! each file's pack and phrase, which is what the panel's search matches.

use std::sync::Arc;

use rust_embed::RustEmbed;

use super::input_area_view::PickerMedia;

#[derive(RustEmbed)]
#[folder = "assets/stickers"]
#[include = "*.webp"]
#[include = "index.txt"]
struct Packs;

/// The packs, in the order the panel offers them.
pub const PACKS: [(&str, &str); 3] = [
    ("hinglish", "Hinglish"),
    ("english", "English"),
    ("memes", "Memes"),
];

/// The prefix that names a sticker from an imported pack: `user/<pack>/<file>`.
const USER: &str = "user/";

/// One sticker's bytes, to send: built in, or from an imported pack.
#[must_use]
pub fn bytes(name: &str) -> Option<Vec<u8>> {
    if let Some(rest) = name.strip_prefix(USER) {
        let (pack, file) = rest.split_once('/')?;
        if [pack, file]
            .iter()
            .any(|part| part.is_empty() || part.contains(['/', '\\']) || part.starts_with('.'))
        {
            return None;
        }
        let root = super::sticker_import::packs_dir()?;
        return std::fs::read(root.join(pack).join(file)).ok();
    }
    Packs::get(&format!("{name}.webp")).map(|file| file.data.into_owned())
}

/// An imported pack, ready for the panel.
#[derive(Clone)]
pub struct UserShelf {
    pub id: gpui::SharedString,
    pub title: gpui::SharedString,
    pub tiles: Vec<PickerMedia>,
}

thread_local! {
    static USER_SHELVES: std::cell::RefCell<Option<Vec<UserShelf>>> =
        const { std::cell::RefCell::new(None) };
}

/// The imported packs, read from disk once and kept until an import or a
/// removal says they changed.
#[must_use]
pub fn user_shelves() -> Vec<UserShelf> {
    USER_SHELVES.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(load_user_shelves)
            .clone()
    })
}

/// Forget the cached shelves, after packs were added or removed.
pub fn invalidate_user_shelves() {
    USER_SHELVES.with(|cell| *cell.borrow_mut() = None);
}

fn load_user_shelves() -> Vec<UserShelf> {
    let Some(root) = super::sticker_import::packs_dir() else {
        return Vec::new();
    };
    super::sticker_import::list(&root)
        .into_iter()
        .map(|pack| {
            let tiles = pack
                .stickers
                .iter()
                .filter_map(|path| {
                    let file = path.file_name()?.to_string_lossy().into_owned();
                    let data = std::fs::read(path).ok()?;
                    let name = format!("{USER}{}/{file}", pack.id);
                    Some(PickerMedia {
                        chat_jid: String::new(),
                        message_id: name.clone(),
                        sticker: true,
                        label: pack.title.clone(),
                        image: Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Webp, data)),
                        builtin: Some(name),
                    })
                })
                .collect();
            UserShelf {
                id: pack.id.into(),
                title: pack.title.into(),
                tiles,
            }
        })
        .collect()
}

/// Every built-in sticker as a panel tile, decoded once per process.
#[must_use]
pub fn tiles() -> Vec<PickerMedia> {
    thread_local! {
        static TILES: Vec<PickerMedia> = load();
    }
    TILES.with(Clone::clone)
}

fn load() -> Vec<PickerMedia> {
    let Some(index) = Packs::get("index.txt") else {
        return Vec::new();
    };
    String::from_utf8_lossy(&index.data)
        .lines()
        .filter_map(|line| {
            let (name, phrase) = line.split_once('\t')?;
            let data = Packs::get(&format!("{name}.webp"))?.data.into_owned();
            Some(PickerMedia {
                chat_jid: String::new(),
                message_id: name.to_string(),
                sticker: true,
                label: phrase.to_string(),
                image: Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Webp, data)),
                builtin: Some(name.to_string()),
            })
        })
        .collect()
}

/// Which pack a sticker belongs to, from its name: the built-in pack, or an
/// imported pack's id.
#[must_use]
pub fn pack_of(name: &str) -> &str {
    if let Some(rest) = name.strip_prefix(USER) {
        return rest.split_once('/').map_or(rest, |(pack, _)| pack);
    }
    name.split_once('-').map_or(name, |(pack, _)| pack)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_sticker_is_built_in_and_small_enough_to_send() {
        let tiles = tiles();
        assert!(tiles.len() >= 50, "{} stickers", tiles.len());
        for tile in &tiles {
            let name = tile.builtin.as_deref().unwrap();
            let data = bytes(name).expect("listed sticker is embedded");
            // WhatsApp refuses a static sticker over 100 KB.
            assert!(data.len() < 100 * 1024, "{name} is {} bytes", data.len());
            assert!(PACKS.iter().any(|(pack, _)| *pack == pack_of(name)));
        }
    }
}
