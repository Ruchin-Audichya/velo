//! Hand-drawn doodle wallpapers.
//!
//! Each drawing is one square that repeats without a seam, embedded as a grey
//! mask in which white is a full line. It is resized to the exact device
//! pixels it covers and tinted with the theme's ink once, off the UI thread;
//! after that a frame is a handful of textured quads.
//!
//! The squares are laid out from the window's corner, not the element's, so
//! the drawing lies still while messages scroll and panels open over it.

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use gpui::{
    App, AppContext as _, Asset, Bounds, ContentMask, Entity, Global, IntoElement, Pixels, Point,
    RenderImage, Styled as _, WeakEntity, Window, canvas, point, px, size,
};

use super::palette::Palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Doodle {
    Ballpoint,
    FeltTip,
    Storybook,
    Sketchbook,
}

impl Doodle {
    fn mask(self) -> &'static [u8] {
        match self {
            Self::Ballpoint => {
                include_bytes!("../../assets/wallpapers/doodles/ballpoint.png")
            }
            Self::FeltTip => include_bytes!("../../assets/wallpapers/doodles/felt-tip.png"),
            Self::Storybook => {
                include_bytes!("../../assets/wallpapers/doodles/storybook.png")
            }
            Self::Sketchbook => {
                include_bytes!("../../assets/wallpapers/doodles/sketchbook.png")
            }
        }
    }

    /// How opaque a full line is. The heavier the pen, the fainter its ink:
    /// words come first, and the four should weigh the same behind them.
    fn strength(self, dark: bool) -> f32 {
        match (self, dark) {
            (Self::Ballpoint, true) => 0.11,
            (Self::Ballpoint, false) => 0.15,
            (Self::FeltTip, true) => 0.075,
            (Self::FeltTip, false) => 0.10,
            (Self::Storybook, true) => 0.105,
            (Self::Storybook, false) => 0.145,
            (Self::Sketchbook, true) => 0.08,
            (Self::Sketchbook, false) => 0.11,
        }
    }

    /// The drawing over the whole of its parent, which has to be `relative`.
    pub fn paint(
        self,
        palette: &Palette,
        dark: bool,
        scale: DoodleSize,
    ) -> impl IntoElement + use<> {
        self.layer(palette, dark, scale, false)
    }

    /// The same drawing at the same size for a picker card, a little
    /// stronger because there it is looked at rather than past.
    pub fn preview(
        self,
        palette: &Palette,
        dark: bool,
        scale: DoodleSize,
    ) -> impl IntoElement + use<> {
        self.layer(palette, dark, scale, true)
    }

    fn layer(
        self,
        palette: &Palette,
        dark: bool,
        scale: DoodleSize,
        preview: bool,
    ) -> impl IntoElement + use<> {
        let ink = palette.foreground;
        canvas(
            move |bounds, window, cx| {
                let device = window.scale_factor();
                let side = scale.side(window.rem_size(), device);
                let part = preview.then(|| {
                    let pixels = |length: Pixels| {
                        ((f32::from(length) * device).ceil() as u32).clamp(1, side)
                    };
                    (pixels(bounds.size.width), pixels(bounds.size.height))
                });
                tile(
                    TileKey {
                        doodle: self,
                        ink: ink.0,
                        dark,
                        scale,
                        side,
                        part,
                    },
                    window,
                    cx,
                )
            },
            move |bounds, tile, window, _| {
                let Some(tile) = tile else { return };
                let device = window.scale_factor();
                let drawn = tile
                    .size(0)
                    .map(|length| px(i32::from(length) as f32 / device));
                let squares = if preview {
                    vec![Bounds::new(bounds.origin, drawn)]
                } else {
                    squares(bounds, drawn.width)
                };
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for square in squares {
                        if let Err(error) = window.paint_image(
                            square,
                            square,
                            Default::default(),
                            tile.clone(),
                            0,
                            false,
                        ) {
                            log::warn!("doodle wallpaper: {error}");
                        }
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

/// How large the drawings are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DoodleSize {
    Small,
    /// The largest motifs are about the size of a profile picture.
    #[default]
    Medium,
    Large,
}

impl DoodleSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    /// The value written to `theme.json`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => crate::tr!(DoodleSmall),
            Self::Medium => crate::tr!(DoodleMedium),
            Self::Large => crate::tr!(DoodleLarge),
        }
    }

    /// The repeating square in device pixels. Whole ones, so neighbours meet
    /// exactly and the resized drawing is never filtered a second time.
    fn side(self, rem: Pixels, device: f32) -> u32 {
        let rems = match self {
            Self::Small => 27.,
            Self::Medium => 35.,
            Self::Large => 44.,
        };
        ((f32::from(rem) * rems * device).round() as u32).max(1)
    }

    /// Smaller drawings have thinner lines, which need a little more ink.
    fn ink(self) -> f32 {
        match self {
            Self::Small => 1.15,
            Self::Medium => 1.08,
            Self::Large => 1.,
        }
    }
}

impl FromStr for DoodleSize {
    type Err = UnknownDoodleSizeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|size| size.id() == s)
            .ok_or_else(|| UnknownDoodleSizeError(s.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownDoodleSizeError(pub String);

impl fmt::Display for UnknownDoodleSizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "unknown doodle_size \"{}\"; expected \"small\", \"medium\" or \"large\"",
            self.0
        )
    }
}

/// Every square that touches `area`, counted from the window's corner.
fn squares(area: Bounds<Pixels>, side: Pixels) -> Vec<Bounds<Pixels>> {
    let from = |edge: Pixels| (edge / side).floor() as i32;
    let to = |edge: Pixels| (edge / side).ceil() as i32;
    let columns = from(area.left())..to(area.right());
    (from(area.top())..to(area.bottom()))
        .flat_map(|row| columns.clone().map(move |column| (column, row)))
        .map(|(column, row)| -> (Point<Pixels>, _) {
            (
                point(side * column as f32, side * row as f32),
                size(side, side),
            )
        })
        .map(|(origin, size)| Bounds::new(origin, size))
        .collect()
}

/// Everything a finished tile depends on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TileKey {
    doodle: Doodle,
    ink: u32,
    dark: bool,
    scale: DoodleSize,
    side: u32,
    /// A picker card keeps only the corner it shows.
    part: Option<(u32, u32)>,
}

struct Baker;

impl Asset for Baker {
    type Source = TileKey;
    type Output = Option<Arc<RenderImage>>;

    // An `async fn` would hold on to the borrowed `App`, and this runs away
    // from the UI thread.
    #[expect(clippy::manual_async_fn)]
    fn load(key: TileKey, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            bake(&key)
                .inspect_err(|error| log::warn!("doodle wallpaper: {error}"))
                .ok()
                .map(Arc::new)
        }
    }
}

/// The embedded masks are squares of this many pixels: enough for the large
/// size on a screen at 200 %.
const MASK_SIDE: u32 = 1408;

fn bake(key: &TileKey) -> image::ImageResult<RenderImage> {
    use image::imageops;
    let mut mask = image::load_from_memory_with_format(key.doodle.mask(), image::ImageFormat::Png)?
        .into_luma8();
    let (width, height) = key.part.unwrap_or((key.side, key.side));
    if key.part.is_some() {
        let source = |pixels: u32| (pixels * MASK_SIDE).div_ceil(key.side);
        mask = imageops::crop_imm(&mask, 0, 0, source(width), source(height)).to_image();
    }
    let lines = imageops::resize(&mask, width, height, imageops::FilterType::Lanczos3);
    let strength =
        key.doodle.strength(key.dark) * key.scale.ink() * if key.part.is_some() { 1.3 } else { 1. };
    let alpha = line_alpha(key.side, strength);
    let [_, red, green, blue] = key.ink.to_be_bytes();
    // GPUI wants the channels as BGRA.
    let pixels = image::RgbaImage::from_fn(width, height, |x, y| {
        let line = lines.get_pixel(x, y).0[0];
        image::Rgba([blue, green, red, alpha[usize::from(line)]])
    });
    Ok(RenderImage::new(smallvec::smallvec![image::Frame::new(
        pixels
    )]))
}

/// The opacity of each shade in the resized mask.
///
/// A line thinner than a pixel comes out of the resize as a grey smear. Its
/// middle is made a full line and its faint edges nothing, so it stays sharp;
/// the smaller the square, the less of the middle is left to find.
fn line_alpha(side: u32, strength: f32) -> [u8; 256] {
    const FAINT: f32 = 40.;
    let full = (90. + side as f32 * 0.1875).min(255.);
    std::array::from_fn(|shade| {
        let line = ((shade as f32 - FAINT) / (full - FAINT)).clamp(0., 1.);
        (line * strength * 255.).round() as u8
    })
}

/// A tile that something still shows.
struct Tile {
    key: TileKey,
    image: Option<Arc<RenderImage>>,
}

/// GPUI's asset cache keeps a finished load until told otherwise. Each
/// painted layer holds its tile here through element state, and the last
/// holder takes the pixels and their atlas entry with it.
#[derive(Default)]
struct Tiles {
    shown: HashMap<TileKey, WeakEntity<Tile>>,
    /// The conversation's own tile outlives a visit to another screen, so
    /// coming back does not start from a blank wall.
    conversation: Option<Entity<Tile>>,
}

impl Global for Tiles {}

/// The finished tile, or `None` while it is made. The view that asked is
/// drawn again when it is ready.
fn tile(key: TileKey, window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    let known = cx
        .default_global::<Tiles>()
        .shown
        .get(&key)
        .and_then(WeakEntity::upgrade);
    let tile = known.unwrap_or_else(|| {
        let tile = cx.new(|cx| {
            cx.on_release(retire).detach();
            Tile {
                key: key.clone(),
                image: None,
            }
        });
        cx.default_global::<Tiles>()
            .shown
            .insert(key.clone(), tile.downgrade());
        tile
    });
    if key.part.is_none() {
        cx.default_global::<Tiles>().conversation = Some(tile.clone());
    }
    window.with_global_id("doodle-tile".into(), |id, window| {
        window.with_element_state(id, |_: Option<Entity<Tile>>, _| ((), tile.clone()));
    });
    tile.update(cx, |tile, cx| {
        if tile.image.is_none() {
            tile.image = window.use_asset::<Baker>(&tile.key, cx).flatten();
        }
        tile.image.clone()
    })
}

fn retire(tile: &mut Tile, cx: &mut App) {
    let (key, image) = (tile.key.clone(), tile.image.take());
    cx.defer(move |cx| {
        let tiles = cx.default_global::<Tiles>();
        // Asked for again between the release and now.
        if tiles
            .shown
            .get(&key)
            .and_then(WeakEntity::upgrade)
            .is_some()
        {
            return;
        }
        tiles.shown.remove(&key);
        cx.remove_asset::<Baker>(&key);
        if let Some(image) = image {
            cx.drop_image(image, None);
        }
    });
}

/// Let go of the conversation's tile once another wallpaper is chosen.
pub(super) fn release(cx: &mut App) {
    if cx.has_global::<Tiles>() {
        cx.global_mut::<Tiles>().conversation = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Preset;
    use gpui::{ParentElement as _, Render, TestAppContext, VisualTestContext, div};

    const ALL: [Doodle; 4] = [
        Doodle::Ballpoint,
        Doodle::FeltTip,
        Doodle::Storybook,
        Doodle::Sketchbook,
    ];

    fn key(doodle: Doodle, side: u32, part: Option<(u32, u32)>) -> TileKey {
        TileKey {
            doodle,
            ink: 0x10_20_30,
            dark: false,
            scale: DoodleSize::Medium,
            side,
            part,
        }
    }

    #[test]
    fn masks_are_grey_squares_that_repeat_without_a_seam() {
        for doodle in ALL {
            let mask = image::load_from_memory(doodle.mask()).unwrap();
            assert_eq!(mask.color(), image::ColorType::L8, "{doodle:?}");
            let mask = mask.into_luma8();
            assert_eq!(mask.dimensions(), (MASK_SIDE, MASK_SIDE), "{doodle:?}");
            // Across an edge the picture changes no more than between any two
            // neighbouring lines inside it.
            let last = MASK_SIDE - 1;
            let step = |at: &dyn Fn(u32, u32) -> u8, a, b| {
                (0..MASK_SIDE)
                    .map(|i| u64::from(at(a, i).abs_diff(at(b, i))))
                    .sum::<u64>()
            };
            let column = |x, y| mask.get_pixel(x, y).0[0];
            let row = |y, x| mask.get_pixel(x, y).0[0];
            for at in [&column as &dyn Fn(u32, u32) -> u8, &row] {
                let inside = (1..last).step_by(61).map(|i| step(at, i, i + 1)).max();
                let edge = step(at, last, 0);
                assert!(edge * 2 <= inside.unwrap() * 3, "{doodle:?}: {edge}");
            }
        }
    }

    #[test]
    fn a_tile_carries_the_theme_ink_and_keeps_its_ground_clear() {
        for doodle in ALL {
            let tile = bake(&key(doodle, 560, None)).unwrap();
            assert_eq!(tile.size(0).map(i32::from), size(560, 560));
            let pixels = tile.as_bytes(0).unwrap().as_chunks::<4>().0;
            assert!(pixels.iter().all(|p| p[..3] == [0x30, 0x20, 0x10]));
            let clear = pixels.iter().filter(|p| p[3] == 0).count();
            assert!(clear * 2 > pixels.len(), "{doodle:?} is mostly ink");
            let full = (doodle.strength(false) * DoodleSize::Medium.ink() * 255.).round();
            let darkest = pixels.iter().map(|p| p[3]).max().unwrap();
            assert_eq!(f32::from(darkest), full, "{doodle:?} lost its lines");
        }
    }

    #[test]
    fn a_card_shows_the_corner_of_the_same_drawing() {
        let whole = bake(&key(Doodle::Ballpoint, 560, None)).unwrap();
        let part = bake(&key(Doodle::Ballpoint, 560, Some((180, 80)))).unwrap();
        assert_eq!(part.size(0).map(i32::from), size(180, 80));
        let lines = |tile: &RenderImage, width: usize| -> Vec<bool> {
            let pixels = tile.as_bytes(0).unwrap().as_chunks::<4>().0;
            (0..70)
                .flat_map(|y| (0..170).map(move |x| y * width + x))
                .map(|at| pixels[at][3] > 12)
                .collect()
        };
        let (whole, part) = (lines(&whole, 560), lines(&part, 180));
        let differ = whole.iter().zip(&part).filter(|(a, b)| a != b).count();
        assert!(differ * 20 < whole.len(), "{differ} of {}", whole.len());
    }

    /// Text without a bubble (names, times, an empty chat) sits right on the
    /// drawing, so a line may never take much from it, in any theme.
    #[test]
    fn lines_stay_behind_the_words_in_every_preset() {
        for preset in Preset::ALL {
            let palette = preset.palette();
            let paper = crate::theme::wallpaper::paper(&palette, preset);
            assert!(
                preset.is_liquid() || palette.message_received.contrast(paper) >= 1.03,
                "{preset:?}: received bubbles vanish"
            );
            for doodle in ALL {
                let strength = doodle.strength(preset.is_dark()) * DoodleSize::Small.ink();
                let line = paper.mix(palette.foreground, strength);
                let seen = line.contrast(paper);
                assert!(
                    (1.08..=1.6).contains(&seen),
                    "{preset:?} {doodle:?}: a line at {seen}"
                );
                let text = palette.foreground.contrast(line);
                assert!(text >= 4.5, "{preset:?} {doodle:?}: text at {text}");
            }
        }
    }

    #[test]
    fn squares_cover_the_area_and_stay_on_the_window_grid() {
        let side = px(560.);
        for (left, top) in [(0., 0.), (312., 96.), (560., 560.)] {
            let area = Bounds::new(point(px(left), px(top)), size(px(1000.), px(700.)));
            let all = squares(area, side);
            let covered: f32 = all
                .iter()
                .map(|square| square.intersect(&area).size)
                .map(|seen| f32::from(seen.width) * f32::from(seen.height))
                .sum();
            assert_eq!(covered, 700_000.);
            for square in all {
                assert_eq!(f32::from(square.left()) % 560., 0.);
                assert_eq!(f32::from(square.top()) % 560., 0.);
            }
        }
    }

    #[test]
    fn a_square_is_whole_device_pixels_at_any_screen_scale() {
        assert_eq!(DoodleSize::default().side(px(16.), 1.), 560);
        assert_eq!(DoodleSize::Medium.side(px(16.), 1.25), 700);
        assert_eq!(DoodleSize::Large.side(px(16.), 2.), MASK_SIDE);
        assert!(DoodleSize::Small.side(px(16.), 1.) < 560);
    }

    struct Wall(Option<DoodleSize>);

    impl Render for Wall {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div().relative().size_full().children(
                self.0.map(|scale| {
                    Doodle::Ballpoint.paint(&Preset::ClassicDark.palette(), true, scale)
                }),
            )
        }
    }

    #[gpui::test]
    fn one_tile_is_kept_and_let_go_with_the_wallpaper(cx: &mut TestAppContext) {
        let window = cx.open_window(size(px(900.), px(700.)), |_, _| {
            Wall(Some(DoodleSize::Medium))
        });
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        let held = |visual: &VisualTestContext| {
            visual.read(|cx| {
                let tiles = cx.global::<Tiles>();
                let tile = tiles.conversation.as_ref()?.read(cx);
                assert_eq!(tiles.shown.len(), 1);
                assert!(cx.has_asset::<Baker>(&tile.key));
                Some((tile.key.clone(), tile.image.clone().expect("baked")))
            })
        };
        let show = |visual: &mut VisualTestContext, scale| {
            window
                .update(visual, |wall, _, cx| {
                    wall.0 = scale;
                    cx.notify();
                })
                .unwrap();
            visual.run_until_parked();
        };
        visual.run_until_parked();
        let (medium, first) = held(&visual).unwrap();

        // Leaving and coming back finds the same pixels.
        show(&mut visual, None);
        show(&mut visual, Some(DoodleSize::Medium));
        assert!(Arc::ptr_eq(&first, &held(&visual).unwrap().1));

        // Another size replaces them, atlas entry included.
        show(&mut visual, Some(DoodleSize::Large));
        let (large, _) = held(&visual).unwrap();
        assert!(!visual.read(|cx| cx.has_asset::<Baker>(&medium)));
        assert!(!visual.update(|window, _| window.has_image_atlas_entry(&first)));

        // And another wallpaper leaves nothing behind.
        show(&mut visual, None);
        visual.update(|_, cx| release(cx));
        visual.run_until_parked();
        assert!(!visual.read(|cx| cx.has_asset::<Baker>(&large)));
        assert!(visual.read(|cx| cx.global::<Tiles>().shown.is_empty()));
    }
}
