//! Combines gpui-kit-assets with our custom icons.

use anyhow::anyhow;
use gpui::{AssetSource, Result, SharedString};
use rust_embed::RustEmbed;
use std::borrow::Cow;

/// Our custom icons embedded at compile time
#[derive(RustEmbed)]
#[folder = "assets"]
#[include = "icons/**/*.svg"]
pub struct CustomIcons;

/// gpui-component's own icon set, embedded rather than fetched.
///
/// Only on the web, and only because its own asset source downloads them
/// there — one request per icon, from an endpoint a static export does not
/// have. `build.rs` copies them into `OUT_DIR` from where the crate says they
/// are. On the desktop the fallback below is that crate's embedded copy and
/// this is not built.
#[cfg(target_family = "wasm")]
#[derive(RustEmbed)]
#[folder = "$OUT_DIR/component-icons"]
#[include = "icons/**/*.svg"]
struct ComponentIcons;

// Serve fixed resource names through GPUI's image cache on every target.
// include_bytes keeps debug builds independent of the launch directory too.
const PREVIEWS: [(&str, &[u8]); 16] = [
    (
        "wallpapers/previews/lagoon-fold.jpg",
        include_bytes!("../assets/wallpapers/previews/lagoon-fold.jpg"),
    ),
    (
        "wallpapers/previews/orchid-silk.jpg",
        include_bytes!("../assets/wallpapers/previews/orchid-silk.jpg"),
    ),
    (
        "wallpapers/previews/alpine-dawn.jpg",
        include_bytes!("../assets/wallpapers/previews/alpine-dawn.jpg"),
    ),
    (
        "wallpapers/previews/pacific-mist.jpg",
        include_bytes!("../assets/wallpapers/previews/pacific-mist.jpg"),
    ),
    (
        "wallpapers/previews/solar-bloom.jpg",
        include_bytes!("../assets/wallpapers/previews/solar-bloom.jpg"),
    ),
    (
        "wallpapers/previews/lunar-eclipse.jpg",
        include_bytes!("../assets/wallpapers/previews/lunar-eclipse.jpg"),
    ),
    (
        "wallpapers/previews/aurora-veil.jpg",
        include_bytes!("../assets/wallpapers/previews/aurora-veil.jpg"),
    ),
    (
        "wallpapers/previews/ocean-glass.jpg",
        include_bytes!("../assets/wallpapers/previews/ocean-glass.jpg"),
    ),
    (
        "wallpapers/previews/liquid-mercury.jpg",
        include_bytes!("../assets/wallpapers/previews/liquid-mercury.jpg"),
    ),
    (
        "wallpapers/previews/midnight-blue.jpg",
        include_bytes!("../assets/wallpapers/previews/midnight-blue.jpg"),
    ),
    (
        "wallpapers/previews/sunset-coast.jpg",
        include_bytes!("../assets/wallpapers/previews/sunset-coast.jpg"),
    ),
    (
        "wallpapers/previews/northern-lights.jpg",
        include_bytes!("../assets/wallpapers/previews/northern-lights.jpg"),
    ),
    (
        "wallpapers/previews/soft-mesh.jpg",
        include_bytes!("../assets/wallpapers/previews/soft-mesh.jpg"),
    ),
    (
        "wallpapers/previews/deep-space.jpg",
        include_bytes!("../assets/wallpapers/previews/deep-space.jpg"),
    ),
    (
        "wallpapers/previews/frosted-peaks.jpg",
        include_bytes!("../assets/wallpapers/previews/frosted-peaks.jpg"),
    ),
    (
        "wallpapers/previews/liquid-ribbons.jpg",
        include_bytes!("../assets/wallpapers/previews/liquid-ribbons.jpg"),
    ),
];
const WALLPAPERS: [(&str, &[u8]); 18] = [
    (
        "wallpapers/lagoon-fold.jpg",
        include_bytes!("../assets/wallpapers/lagoon-fold.jpg"),
    ),
    (
        "wallpapers/orchid-silk.jpg",
        include_bytes!("../assets/wallpapers/orchid-silk.jpg"),
    ),
    (
        "wallpapers/alpine-dawn.jpg",
        include_bytes!("../assets/wallpapers/alpine-dawn.jpg"),
    ),
    (
        "wallpapers/pacific-mist.jpg",
        include_bytes!("../assets/wallpapers/pacific-mist.jpg"),
    ),
    (
        "wallpapers/solar-bloom.jpg",
        include_bytes!("../assets/wallpapers/solar-bloom.jpg"),
    ),
    (
        "wallpapers/lunar-eclipse.jpg",
        include_bytes!("../assets/wallpapers/lunar-eclipse.jpg"),
    ),
    (
        "wallpapers/aurora-veil.jpg",
        include_bytes!("../assets/wallpapers/aurora-veil.jpg"),
    ),
    (
        "wallpapers/ocean-glass.jpg",
        include_bytes!("../assets/wallpapers/ocean-glass.jpg"),
    ),
    (
        "wallpapers/liquid-mercury.jpg",
        include_bytes!("../assets/wallpapers/liquid-mercury.jpg"),
    ),
    (
        "wallpapers/midnight-blue.jpg",
        include_bytes!("../assets/wallpapers/midnight-blue.jpg"),
    ),
    (
        "wallpapers/sunset-coast.jpg",
        include_bytes!("../assets/wallpapers/sunset-coast.jpg"),
    ),
    (
        "wallpapers/northern-lights.jpg",
        include_bytes!("../assets/wallpapers/northern-lights.jpg"),
    ),
    (
        "wallpapers/soft-mesh.jpg",
        include_bytes!("../assets/wallpapers/soft-mesh.jpg"),
    ),
    (
        "wallpapers/deep-space.jpg",
        include_bytes!("../assets/wallpapers/deep-space.jpg"),
    ),
    (
        "wallpapers/frosted-peaks.jpg",
        include_bytes!("../assets/wallpapers/frosted-peaks.jpg"),
    ),
    (
        "wallpapers/liquid-ribbons.jpg",
        include_bytes!("../assets/wallpapers/liquid-ribbons.jpg"),
    ),
    (
        "wallpapers/blue-tide.jpg",
        include_bytes!("../assets/wallpapers/blue-tide.jpg"),
    ),
    (
        "wallpapers/golden-coast.jpg",
        include_bytes!("../assets/wallpapers/golden-coast.jpg"),
    ),
];

/// Combined asset source that first checks our custom icons,
/// then falls back to gpui-component's set.
pub struct Assets;

/// The set to fall back to, however this build carries it.
#[cfg(not(target_family = "wasm"))]
fn fallback_load(path: &str) -> Result<Option<Cow<'static, [u8]>>> {
    gpui_kit_assets::Assets.load(path)
}

#[cfg(target_family = "wasm")]
fn fallback_load(path: &str) -> Result<Option<Cow<'static, [u8]>>> {
    Ok(ComponentIcons::get(path).map(|file| file.data))
}

#[cfg(not(target_family = "wasm"))]
fn fallback_list(path: &str) -> Result<Vec<SharedString>> {
    gpui_kit_assets::Assets.list(path)
}

#[cfg(target_family = "wasm")]
fn fallback_list(path: &str) -> Result<Vec<SharedString>> {
    Ok(ComponentIcons::iter()
        .filter_map(|p| p.starts_with(path).then(|| p.into()))
        .collect())
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }

        if let Some((_, data)) = WALLPAPERS
            .iter()
            .chain(&PREVIEWS)
            .find(|(name, _)| *name == path)
        {
            return Ok(Some(Cow::Borrowed(*data)));
        }
        // First try our custom icons
        if let Some(data) = CustomIcons::get(path) {
            return Ok(Some(data.data));
        }

        // Fall back to gpui-component's set
        fallback_load(path).map_err(|e| anyhow!("could not find asset at path \"{path}\": {e}"))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        // Combine both lists
        let mut items: Vec<SharedString> = CustomIcons::iter()
            .filter_map(|p| p.starts_with(path).then(|| p.into()))
            .collect();

        items.extend(
            WALLPAPERS
                .iter()
                .chain(&PREVIEWS)
                .filter(|(name, _)| name.starts_with(path))
                .map(|(name, _)| SharedString::from(*name)),
        );
        if let Ok(component_items) = fallback_list(path) {
            for item in component_items {
                if !items.contains(&item) {
                    items.push(item);
                }
            }
        }

        Ok(items)
    }
}

/// [`Assets`] with the icons in the chosen style.
///
/// GPUI keeps what it has drawn under the icon's name, so the style is chosen
/// once, when the app starts.
pub struct StyledAssets {
    pub icons: crate::theme::icon_style::IconStyle,
}

impl AssetSource for StyledAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(name) = path.strip_prefix("icons/")
            && let Some(icon) =
                CustomIcons::get(&format!("icons/styles/{}/{name}", self.icons.id()))
        {
            return Ok(Some(icon.data));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Assets.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallpaper_picker_paths_decode_offline() {
        let listed = Assets.list("wallpapers/").unwrap();
        let paths: Vec<_> = crate::theme::wallpaper::Wallpaper::ALL
            .into_iter()
            .filter_map(|w| w.image())
            .collect();
        assert_eq!(paths.len(), WALLPAPERS.len());
        for (preview, _) in PREVIEWS {
            assert!(paths.contains(&preview.replace("previews/", "").as_str()));
            let data = Assets.load(preview).unwrap().unwrap();
            let image = image::load_from_memory(&data).unwrap();
            assert_eq!((image.width(), image.height()), (240, 150));
        }
        for path in paths {
            assert!(listed.iter().any(|entry| entry.as_ref() == path));
            let data = Assets.load(path).unwrap().unwrap();
            let image = image::load_from_memory(&data).unwrap();
            assert!(image.width() >= 1400 && image.height() >= 900);
        }
    }

    #[test]
    fn upstream_icons_load_through_the_fallback() {
        let listed = fallback_list("icons/").expect("upstream icon list");
        assert!(!listed.is_empty());
        for name in listed {
            let bytes = fallback_load(&name)
                .unwrap_or_else(|e| panic!("{name} failed to load: {e}"))
                .unwrap_or_else(|| panic!("{name} resolved to nothing"));
            assert!(
                bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml"),
                "{name} does not look like an SVG"
            );
        }
    }

    /// The `#[folder]`/`#[include]` pair is resolved at build time, so a
    /// renamed or moved icon fails here rather than as a blank button.
    #[test]
    fn every_embedded_icon_loads() {
        let icons: Vec<String> = CustomIcons::iter().map(|p| p.to_string()).collect();
        assert!(!icons.is_empty(), "no icons were embedded at all");

        for name in &icons {
            let loaded = Assets
                .load(name)
                .unwrap_or_else(|e| panic!("{name} failed to load: {e}"));
            let bytes = loaded.unwrap_or_else(|| panic!("{name} resolved to nothing"));
            assert!(
                bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml"),
                "{name} does not look like an SVG"
            );
        }
    }

    /// `list` is what gpui asks for icon lookup; a prefix that matches nothing
    /// is a silently missing icon rather than an error.
    #[test]
    fn list_returns_our_icons_under_their_prefix() {
        let listed = Assets.list("icons/").expect("list");
        for name in CustomIcons::iter() {
            assert!(
                listed.iter().any(|p| p.as_ref() == name.as_ref()),
                "{name} missing from list"
            );
        }
    }
}
