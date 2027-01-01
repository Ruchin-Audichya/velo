//! Chat wallpapers: what the conversation is drawn on.
//!
//! Most backgrounds are procedural. The two photographic and optical
//! designs use cached embedded resources shared with the Appearance picker.
//! The doodles are repeating drawings with a module of their own.
//! The image is stationary while the virtualized conversation scrolls.
//!
//! Colours live here rather than in the palette for the reason the palette
//! gives for its speaker ramp: a wallpaper is a *set* of stops chosen to sit
//! behind both bubble colours, and handing its stops out one key at a time in
//! `theme.json` would be a way to break that set one key at a time. The file
//! chooses *which* wallpaper; this module owns what each one looks like.

use std::fmt;
use std::str::FromStr;

use gpui::{
    Bounds, Div, Hsla, ParentElement as _, Styled as _, StyledImage as _, canvas, div,
    linear_color_stop, linear_gradient, point, size,
};
use serde::{Deserialize, Serialize};

use super::doodle::{Doodle, DoodleSize};
use super::palette::{Palette, Preset, Rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wallpaper {
    /// The familiar chat backdrop colour: a deep blue-black in the dark
    /// theme, warm beige in the light one. Solid, so messages read first.
    #[default]
    Classic,
    /// A soft glow from the top corner in the theme's accent: present,
    /// never busy.
    Mist,
    /// The theme's background and nothing else.
    Plain,
    /// Indigo fading into the ground.
    Dusk,
    /// Deep teal.
    Ocean,
    /// Pine green.
    Forest,
    /// A warm ember brown.
    Ember,
    /// Teal and violet glows from opposite corners, like a northern sky.
    Aurora,
    /// Apricot and rose glows: the last light of the day.
    Sunset,
    /// A quiet grid of dots over the ground: texture without a picture.
    Dots,
    /// Soft violet.
    Lavender,
    /// Blush pink.
    Rose,
    /// Fresh mint.
    Mint,
    /// Warm sand.
    Sand,
    /// Deep navy.
    Midnight,
    /// Neutral slate grey.
    Graphite,
    BlueTide,
    AuroraVeil,
    OceanGlass,
    LiquidMercury,
    MidnightBlue,
    SunsetCoast,
    NorthernLights,
    SoftMesh,
    DeepSpace,
    FrostedPeaks,
    LiquidRibbons,
    LagoonFold,
    OrchidSilk,
    AlpineDawn,
    PacificMist,
    SolarBloom,
    LunarEclipse,
    GoldenCoast,
    /// Hand-drawn doodles, one pen each: see [`super::doodle`].
    Ballpoint,
    FeltTip,
    Storybook,
    Sketchbook,
}

/// The Classic backdrop.
const CLASSIC_DARK: Rgb = Rgb(0x111212);
const CLASSIC_LIGHT: Rgb = Rgb(0xefeae2);

const AURORA: (u32, u32) = (0x2dd4bf, 0x8b5cf6);
const SUNSET: (u32, u32) = (0xfb923c, 0xec4899);

impl Wallpaper {
    /// In the order Settings offers them.
    pub const ALL: [Self; 38] = [
        Self::Classic,
        Self::Mist,
        Self::Plain,
        Self::Ballpoint,
        Self::FeltTip,
        Self::Storybook,
        Self::Sketchbook,
        Self::BlueTide,
        Self::AuroraVeil,
        Self::OceanGlass,
        Self::LiquidMercury,
        Self::MidnightBlue,
        Self::SunsetCoast,
        Self::NorthernLights,
        Self::SoftMesh,
        Self::DeepSpace,
        Self::FrostedPeaks,
        Self::LiquidRibbons,
        Self::LagoonFold,
        Self::OrchidSilk,
        Self::AlpineDawn,
        Self::PacificMist,
        Self::SolarBloom,
        Self::LunarEclipse,
        Self::GoldenCoast,
        Self::Dots,
        Self::Aurora,
        Self::Sunset,
        Self::Dusk,
        Self::Ocean,
        Self::Forest,
        Self::Ember,
        Self::Lavender,
        Self::Rose,
        Self::Mint,
        Self::Sand,
        Self::Midnight,
        Self::Graphite,
    ];

    /// The value written to `theme.json`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Mist => "mist",
            Self::Plain => "plain",
            Self::Dusk => "dusk",
            Self::Ocean => "ocean",
            Self::Forest => "forest",
            Self::Ember => "ember",
            Self::Aurora => "aurora",
            Self::Sunset => "sunset",
            Self::Dots => "dots",
            Self::Lavender => "lavender",
            Self::Rose => "rose",
            Self::Mint => "mint",
            Self::Sand => "sand",
            Self::Midnight => "midnight",
            Self::Graphite => "graphite",
            Self::BlueTide => "blue-tide",
            Self::AuroraVeil => "aurora-veil",
            Self::OceanGlass => "ocean-glass",
            Self::LiquidMercury => "liquid-mercury",
            Self::MidnightBlue => "midnight-blue",
            Self::SunsetCoast => "sunset-coast",
            Self::NorthernLights => "northern-lights",
            Self::SoftMesh => "soft-mesh",
            Self::DeepSpace => "deep-space",
            Self::FrostedPeaks => "frosted-peaks",
            Self::LiquidRibbons => "liquid-ribbons",
            Self::LagoonFold => "lagoon-fold",
            Self::OrchidSilk => "orchid-silk",
            Self::AlpineDawn => "alpine-dawn",
            Self::PacificMist => "pacific-mist",
            Self::SolarBloom => "solar-bloom",
            Self::LunarEclipse => "lunar-eclipse",
            Self::GoldenCoast => "golden-coast",
            Self::Ballpoint => "ballpoint",
            Self::FeltTip => "felt-tip",
            Self::Storybook => "storybook",
            Self::Sketchbook => "sketchbook",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic (default)",
            Self::Mist => "Mist",
            Self::Plain => "Plain",
            Self::Dusk => "Dusk",
            Self::Ocean => "Ocean",
            Self::Forest => "Forest",
            Self::Ember => "Ember",
            Self::Aurora => "Aurora",
            Self::Sunset => "Sunset",
            Self::Dots => "Dots",
            Self::Lavender => "Lavender",
            Self::Rose => "Rose",
            Self::Mint => "Mint",
            Self::Sand => "Sand",
            Self::Midnight => "Midnight",
            Self::Graphite => "Graphite",
            Self::BlueTide => "Blue Tide",
            Self::AuroraVeil => "Aurora Veil",
            Self::OceanGlass => "Ocean Glass",
            Self::LiquidMercury => "Liquid Mercury",
            Self::MidnightBlue => "Midnight Blue",
            Self::SunsetCoast => "Sunset Coast",
            Self::NorthernLights => "Northern Lights",
            Self::SoftMesh => "Soft Mesh",
            Self::DeepSpace => "Deep Space",
            Self::FrostedPeaks => "Frosted Peaks",
            Self::LiquidRibbons => "Liquid Ribbons",
            Self::LagoonFold => "Lagoon Fold",
            Self::OrchidSilk => "Orchid Silk",
            Self::AlpineDawn => "Alpine Dawn",
            Self::PacificMist => "Pacific Mist",
            Self::SolarBloom => "Solar Bloom",
            Self::LunarEclipse => "Lunar Eclipse",
            Self::GoldenCoast => "Golden Coast",
            Self::Ballpoint => crate::tr!(DoodleBallpoint),
            Self::FeltTip => crate::tr!(DoodleFeltTip),
            Self::Storybook => crate::tr!(DoodleStorybook),
            Self::Sketchbook => crate::tr!(DoodleSketchbook),
        }
    }

    pub fn image(self) -> Option<&'static str> {
        match self {
            Self::BlueTide => Some("wallpapers/blue-tide.jpg"),
            Self::AuroraVeil => Some("wallpapers/aurora-veil.jpg"),
            Self::OceanGlass => Some("wallpapers/ocean-glass.jpg"),
            Self::LiquidMercury => Some("wallpapers/liquid-mercury.jpg"),
            Self::MidnightBlue => Some("wallpapers/midnight-blue.jpg"),
            Self::SunsetCoast => Some("wallpapers/sunset-coast.jpg"),
            Self::NorthernLights => Some("wallpapers/northern-lights.jpg"),
            Self::SoftMesh => Some("wallpapers/soft-mesh.jpg"),
            Self::DeepSpace => Some("wallpapers/deep-space.jpg"),
            Self::FrostedPeaks => Some("wallpapers/frosted-peaks.jpg"),
            Self::LiquidRibbons => Some("wallpapers/liquid-ribbons.jpg"),
            Self::LagoonFold => Some("wallpapers/lagoon-fold.jpg"),
            Self::OrchidSilk => Some("wallpapers/orchid-silk.jpg"),
            Self::AlpineDawn => Some("wallpapers/alpine-dawn.jpg"),
            Self::PacificMist => Some("wallpapers/pacific-mist.jpg"),
            Self::SolarBloom => Some("wallpapers/solar-bloom.jpg"),
            Self::LunarEclipse => Some("wallpapers/lunar-eclipse.jpg"),
            Self::GoldenCoast => Some("wallpapers/golden-coast.jpg"),
            _ => None,
        }
    }

    /// The drawing this wallpaper is, for the ones that are.
    pub fn doodle(self) -> Option<Doodle> {
        match self {
            Self::Ballpoint => Some(Doodle::Ballpoint),
            Self::FeltTip => Some(Doodle::FeltTip),
            Self::Storybook => Some(Doodle::Storybook),
            Self::Sketchbook => Some(Doodle::Sketchbook),
            _ => None,
        }
    }

    /// The colour the gradient starts from (its top-left corner) in a dark
    /// or light theme. `None` for the wallpapers that are the ground itself.
    fn tint(self, dark: bool) -> Option<Rgb> {
        let (dark_tint, light_tint) = match self {
            Self::Classic
            | Self::Mist
            | Self::Plain
            | Self::Aurora
            | Self::Sunset
            | Self::Dots
            | Self::BlueTide
            | Self::AuroraVeil
            | Self::OceanGlass
            | Self::LiquidMercury
            | Self::MidnightBlue
            | Self::SunsetCoast
            | Self::NorthernLights
            | Self::SoftMesh
            | Self::DeepSpace
            | Self::FrostedPeaks
            | Self::LiquidRibbons
            | Self::LagoonFold
            | Self::OrchidSilk
            | Self::AlpineDawn
            | Self::PacificMist
            | Self::SolarBloom
            | Self::LunarEclipse
            | Self::GoldenCoast
            | Self::Ballpoint
            | Self::FeltTip
            | Self::Storybook
            | Self::Sketchbook => {
                return None;
            }
            Self::Dusk => (0x221a3d, 0xece6fb),
            Self::Ocean => (0x0c2530, 0xdff1f5),
            Self::Forest => (0x112219, 0xe2f1e7),
            Self::Ember => (0x2b1a15, 0xfbebe0),
            Self::Lavender => (0x241d36, 0xf1ebfa),
            Self::Rose => (0x2d1a22, 0xfbe9ee),
            Self::Mint => (0x10261f, 0xe3f5ec),
            Self::Sand => (0x201b13, 0xf6efe2),
            Self::Midnight => (0x0e1730, 0xe7ecf8),
            Self::Graphite => (0x1d1f22, 0xeceef0),
        };
        Some(Rgb(if dark { dark_tint } else { light_tint }))
    }

    /// A representative sample for neighbouring chrome, using the same
    /// stops as paint. Avoid sampling the rendered window on every frame.
    pub(super) fn reflection(self, palette: &Palette) -> Rgb {
        match self {
            Self::Classic => palette.background.mix(palette.ring, 0.12),
            Self::Aurora => palette.background.mix(Rgb(AURORA.0), 0.20),
            Self::Sunset => palette.background.mix(Rgb(SUNSET.0), 0.20),
            Self::BlueTide => Rgb(0x249adf),
            Self::AuroraVeil => Rgb(0x976ded),
            Self::OceanGlass => Rgb(0x069fda),
            Self::LiquidMercury => Rgb(0x999ab0),
            Self::MidnightBlue => Rgb(0x3164ca),
            Self::SunsetCoast => Rgb(0xf08e75),
            Self::NorthernLights => Rgb(0x42cbac),
            Self::SoftMesh => Rgb(0xd985b4),
            Self::DeepSpace => Rgb(0x7646bb),
            Self::FrostedPeaks => Rgb(0x999dd4),
            Self::LiquidRibbons => Rgb(0xe2458d),
            Self::LagoonFold => Rgb(0x128caf),
            Self::OrchidSilk => Rgb(0x9964d9),
            Self::AlpineDawn => Rgb(0xe59781),
            Self::PacificMist => Rgb(0x497e98),
            Self::SolarBloom => Rgb(0xeb6760),
            Self::LunarEclipse => Rgb(0x5252ac),
            Self::GoldenCoast => Rgb(0xf98a46),
            Self::Mist => palette.background.mix(palette.ring, 0.16),
            _ => self.tint(true).unwrap_or(palette.background),
        }
    }

    /// Paint this wallpaper behind `content`.
    ///
    /// Returns a full-size box whose background is the wallpaper. The glow
    /// of `Mist` is a second, translucent layer over the ground, which is
    /// why this returns an element rather than a single fill.
    pub fn paint(self, palette: &Palette, preset: Preset, doodles: DoodleSize) -> Div {
        let dark = preset.is_dark();
        let ground = hsla(palette.background);
        let base = div().size_full().relative();
        if let Some(path) = self.image() {
            return base
                .bg(ground)
                .overflow_hidden()
                .child(
                    gpui::img(path)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover),
                )
                .child(div().absolute().inset_0().bg(ground.opacity(if dark {
                    0.14
                } else {
                    0.19
                })));
        }
        if let Some(doodle) = self.doodle() {
            return base
                .bg(hsla(paper(palette, preset)))
                .child(doodle.paint(palette, dark, doodles));
        }
        match self {
            Self::Plain => base.bg(ground),
            // Classic under glass picks up the material's cool reflection.
            // Plain and every explicitly chosen artwork retain their own paint.
            Self::Classic if preset == Preset::MirrorGlass || preset.is_liquid() => {
                base.bg(linear_gradient(
                    147.,
                    linear_color_stop(hsla(self.reflection(palette)), 0.),
                    linear_color_stop(ground, 0.92),
                ))
            }
            Self::Classic if preset.is_winter() => {
                // Frost at the top of a night, or of a pale day.
                let (from, to) = if dark {
                    (Rgb(0x08101a), Rgb(0x0f1e30))
                } else {
                    (Rgb(0xe4effa), Rgb(0xf5f9fd))
                };
                base.bg(linear_gradient(
                    180.,
                    linear_color_stop(hsla(from), 0.),
                    linear_color_stop(hsla(to), 1.),
                ))
            }
            Self::Classic => base.bg(hsla(if dark { CLASSIC_DARK } else { CLASSIC_LIGHT })),
            Self::Mist => {
                // The theme's own accent, so the glow follows a theme.json
                // that moves `ring`.
                let glow = hsla(palette.ring).opacity(if dark { 0.16 } else { 0.10 });
                let clear = hsla(palette.ring).opacity(0.0);
                base.bg(ground)
                    .child(div().absolute().inset_0().bg(linear_gradient(
                        155.0,
                        linear_color_stop(glow, 0.0),
                        linear_color_stop(clear, 0.65),
                    )))
            }
            Self::Aurora => glows(base.bg(ground), AURORA, dark),
            Self::Sunset => glows(base.bg(ground), SUNSET, dark),
            Self::Dots => {
                let dot = hsla(palette.foreground).opacity(if dark { 0.07 } else { 0.08 });
                base.bg(ground).child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, (), window, _| {
                            // From the rem, like every other size: the
                            // pattern scales with the window's text.
                            let step = window.rem_size() * 1.5;
                            let radius = window.rem_size() * 0.1;
                            let mut y = bounds.top() + step / 2.0;
                            let mut row = 0;
                            while y < bounds.bottom() {
                                // Every other row offset by half a step:
                                // a woven grid, not graph paper.
                                let mut x =
                                    bounds.left() + if row % 2 == 0 { step / 2.0 } else { step };
                                while x < bounds.right() {
                                    window.paint_quad(
                                        gpui::fill(
                                            Bounds::new(
                                                point(x - radius, y - radius),
                                                size(radius * 2.0, radius * 2.0),
                                            ),
                                            dot,
                                        )
                                        .corner_radii(radius),
                                    );
                                    x += step;
                                }
                                y += step * 0.866;
                                row += 1;
                            }
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                )
            }
            _ => {
                let tint = hsla(self.tint(dark).unwrap_or(palette.background));
                base.bg(linear_gradient(
                    150.0,
                    linear_color_stop(tint, 0.0),
                    linear_color_stop(ground, 1.0),
                ))
            }
        }
    }

    /// A small swatch of this wallpaper for the picker: the same paint, at
    /// whatever size the caller gives the box.
    pub fn swatch(self, palette: &Palette, preset: Preset, doodles: DoodleSize) -> Div {
        if let Some(path) = self
            .image()
            .filter(|_| !matches!(self, Self::GoldenCoast | Self::BlueTide))
        {
            return div().size_full().overflow_hidden().child(
                gpui::img(gpui::SharedString::from(
                    path.replace("wallpapers/", "wallpapers/previews/"),
                ))
                .size_full()
                .object_fit(gpui::ObjectFit::Cover),
            );
        }
        if let Some(doodle) = self.doodle() {
            return div()
                .size_full()
                .bg(hsla(paper(palette, preset)))
                .child(doodle.preview(palette, preset.is_dark(), doodles));
        }
        self.paint(palette, preset, doodles)
    }
}

/// What a doodle is drawn on: the theme's own background, unless received
/// bubbles are that very colour. They would be holes in the drawing rather
/// than bubbles, so those themes get Classic's paper. Glass bubbles have an
/// edge of their own.
pub(super) fn paper(palette: &Palette, preset: Preset) -> Rgb {
    let lost = palette.message_received.contrast(palette.background) < 1.03;
    if !lost || preset.is_liquid() {
        palette.background
    } else if preset.is_dark() {
        CLASSIC_DARK
    } else {
        CLASSIC_LIGHT
    }
}

fn hsla(colour: Rgb) -> Hsla {
    gpui::rgb(colour.0).into()
}

/// Two soft glows over `base`, one from the top-left corner and one from the
/// bottom-right, each fading to nothing well before the middle so the
/// conversation itself sits on the plain ground.
fn glows(base: Div, (first, second): (u32, u32), dark: bool) -> Div {
    let strength = if dark { 0.20 } else { 0.14 };
    let layer = |colour: u32, angle: f32| {
        let glow: Hsla = gpui::rgb(colour).into();
        div().absolute().inset_0().bg(linear_gradient(
            angle,
            linear_color_stop(glow.opacity(strength), 0.0),
            linear_color_stop(glow.opacity(0.0), 0.6),
        ))
    };
    base.child(layer(first, 135.0)).child(layer(second, 315.0))
}

impl FromStr for Wallpaper {
    type Err = UnknownWallpaperError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|w| w.id() == s)
            .ok_or_else(|| UnknownWallpaperError(s.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownWallpaperError(pub String);

impl fmt::Display for UnknownWallpaperError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown wallpaper \"{}\"; known wallpapers are ", self.0)?;
        for (i, w) in Wallpaper::ALL.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "\"{}\"", w.id())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette::{
        CLASSIC_DARK as ULTRAMARINE_DARK, CLASSIC_LIGHT as ULTRAMARINE_LIGHT,
    };

    #[test]
    fn every_wallpaper_round_trips_through_its_id() {
        for wallpaper in Wallpaper::ALL {
            assert_eq!(wallpaper.id().parse::<Wallpaper>(), Ok(wallpaper));
        }
        assert!("nope".parse::<Wallpaper>().is_err());
    }

    /// A wallpaper sits behind both bubbles, so its tint must stay close to
    /// the ground it fades into: a dark theme's tint is dark, a light one's
    /// light. Otherwise received bubbles, which are near the ground's colour,
    /// would lose their edge against it.
    #[test]
    fn tints_stay_on_the_ground_side_of_the_bubbles() {
        for wallpaper in Wallpaper::ALL {
            if let Some(tint) = wallpaper.tint(true) {
                assert!(
                    tint.luminance() < ULTRAMARINE_DARK.message_received.luminance() * 0.85,
                    "{} dark tint is lighter than the received bubble",
                    wallpaper.id()
                );
            }
            if let Some(tint) = wallpaper.tint(false) {
                assert!(
                    tint.luminance() > ULTRAMARINE_LIGHT.message_sent.luminance() * 0.9,
                    "{} light tint is too dark for the light theme",
                    wallpaper.id()
                );
            }
        }
    }
}
