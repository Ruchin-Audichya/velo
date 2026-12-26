//! The window's own material: what the desktop draws behind an ordinary
//! theme, and how much of the window lets it show.
//!
//! The glass presets bring a material of their own and are not touched by this
//! one; see [`super::material`], which decides between the two and is what the
//! interface asks for its surfaces.
//!
//! The theme's colour always stays on top as a tint. How thin that tint may be
//! is worked out from the palette: every ink has to stay readable over the
//! worst thing the material can put behind it, whatever is on the desktop.

use std::fmt;
use std::str::FromStr;

use crate::platform::backdrop::{Backdrop, Desktop};
use gpui::WindowBackgroundAppearance as Appearance;

use super::palette::{Palette, Rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowMaterial {
    /// An opaque window, as every theme draws itself.
    #[default]
    Off,
    /// The desktop wallpaper's colours, softly.
    Mica,
    /// The same with more of the wallpaper in it.
    MicaAlt,
    /// Whatever is behind the window, blurred by Windows while it is in use.
    Acrylic,
    /// Whatever is behind the window, blurred, under a light tint.
    Glass,
    /// The same under a tint strong enough for the smallest text.
    Frosted,
}

/// How much of the window the material shows in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SeeThrough {
    /// The title strip and the side rail.
    Frame,
    /// Those, the lists and the side panels. The conversation stays solid.
    #[default]
    Lists,
    /// The conversation too.
    Everything,
}

/// Windows 11 22H2, the first with a documented way to ask for Mica.
const WINDOWS_MATERIALS: u32 = 22621;
/// Windows 10 1809, the first whose blur GPUI turns on.
const WINDOWS_BLUR: u32 = 17763;

impl WindowMaterial {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Mica,
        Self::MicaAlt,
        Self::Acrylic,
        Self::Glass,
        Self::Frosted,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Mica => "mica",
            Self::MicaAlt => "mica-alt",
            Self::Acrylic => "acrylic",
            Self::Glass => "glass",
            Self::Frosted => "frosted",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => crate::tr!(MaterialOff),
            // Windows' own names for these two, in every language.
            Self::Mica => "Mica",
            Self::MicaAlt => "Mica Alt",
            Self::Acrylic => crate::tr!(MaterialAcrylic),
            Self::Glass => crate::tr!(MaterialGlass),
            Self::Frosted => crate::tr!(MaterialFrosted),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Off => crate::tr!(MaterialOffHint),
            Self::Mica => crate::tr!(MaterialMicaHint),
            Self::MicaAlt => crate::tr!(MaterialMicaAltHint),
            Self::Acrylic => crate::tr!(MaterialAcrylicHint),
            Self::Glass => crate::tr!(MaterialGlassHint),
            Self::Frosted => crate::tr!(MaterialFrostedHint),
        }
    }

    /// The choices worth listing on `desktop`. Windows' own materials mean
    /// nothing anywhere else, and a page has no window to be made of anything.
    pub fn listed(desktop: Desktop) -> &'static [Self] {
        match desktop {
            Desktop::Windows { .. } => &Self::ALL,
            Desktop::MacOs | Desktop::Linux { .. } => &[Self::Off, Self::Glass, Self::Frosted],
            Desktop::Web => &[],
        }
    }

    /// Whether `desktop` can draw this one.
    pub fn works_on(self, desktop: Desktop) -> bool {
        match (self, desktop) {
            (Self::Off, _) => true,
            (Self::Mica | Self::MicaAlt | Self::Acrylic, Desktop::Windows { build }) => {
                build >= WINDOWS_MATERIALS
            }
            (Self::Glass | Self::Frosted, Desktop::Windows { build }) => build >= WINDOWS_BLUR,
            (Self::Glass | Self::Frosted, Desktop::MacOs) => true,
            (Self::Glass | Self::Frosted, Desktop::Linux { blurs }) => blurs,
            _ => false,
        }
    }

    /// Why some of the listed choices cannot work on `desktop`.
    pub fn missing(desktop: Desktop) -> Option<&'static str> {
        match desktop {
            Desktop::Windows { build } if build < WINDOWS_MATERIALS => {
                Some(crate::tr!(MaterialNeedsWindows11))
            }
            Desktop::Linux { blurs: false } => Some(crate::tr!(MaterialNeedsBlur)),
            _ => None,
        }
    }

    pub(super) fn backdrop(self, dark: bool) -> Backdrop {
        let appearance = match self {
            Self::Off => return Backdrop::default(),
            // GPUI has no Acrylic. It clears the window for Mica, and the
            // platform half then swaps the material underneath.
            Self::Mica | Self::Acrylic => Appearance::MicaBackdrop,
            Self::MicaAlt => Appearance::MicaAltBackdrop,
            Self::Glass | Self::Frosted => Appearance::Blurred,
        };
        Backdrop {
            appearance,
            acrylic: self == Self::Acrylic,
            dark: Some(dark),
        }
    }

    /// The brightest thing this material can put behind a dark theme, or the
    /// darkest behind a light one.
    ///
    /// A blur passes on whatever is there, up to a white page or a black
    /// screen. Windows holds the brightness of its own materials close to a
    /// fixed grey, and draws a flat one while the window is not in use; these
    /// are the furthest of the two with a little to spare.
    fn extreme(self, dark: bool) -> Rgb {
        Rgb(match (self, dark) {
            (Self::Mica, true) => 0x303030,
            (Self::Mica, false) => 0xe0e0e0,
            (Self::MicaAlt, true) => 0x282828,
            (Self::MicaAlt, false) => 0xc8c8c8,
            (Self::Acrylic, true) => 0x585858,
            (Self::Acrylic, false) => 0xcccccc,
            (Self::Off | Self::Glass | Self::Frosted, true) => 0xffffff,
            (Self::Off | Self::Glass | Self::Frosted, false) => 0x000000,
        })
    }

    /// Work out the tint for `palette`, or `None` where even the thinnest
    /// see-through would cost a hand-edited palette its contrast.
    pub(super) fn tint(self, palette: &Palette, dark: bool) -> Option<Tint> {
        let behind = self.extreme(dark);
        // Deepening the tint lets more of a blurred desktop through at the
        // same contrast, as the backing under Mirror Glass does.
        let colour = match self {
            Self::Off => return None,
            Self::Glass | Self::Frosted => palette
                .sidebar
                .mix(if dark { Rgb(0x000000) } else { Rgb(0xffffff) }, 0.5),
            _ => palette.sidebar,
        };
        // Glass trades some of the contrast of small print over an extreme
        // desktop for being glass. Frosted and the rest give nothing up.
        let small = if self == Self::Glass { 3.0 } else { 4.5 };
        let floors = [
            (palette.foreground, 4.5),
            (palette.muted_foreground, 4.5),
            (palette.subtle_foreground, small),
            (palette.primary, small),
            (palette.danger, small),
        ];
        // Percent of the material that may show, whatever the contrast allows,
        // so that the window is still recognisably the theme somebody chose.
        // Acrylic's grey is close to a selected row's own.
        let most = if self == Self::Acrylic { 40 } else { 70 };
        let through = (1..=most)
            .map(|percent| percent as f32 / 100.0)
            .take_while(|&through| {
                let ground = colour.mix(behind, through);
                floors
                    .iter()
                    .all(|(ink, floor)| ink.contrast(ground) >= *floor)
            })
            .last()?;
        Some(Tint {
            colour,
            opacity: 1.0 - through,
            ground: colour.mix(behind, through),
        })
    }
}

/// The theme's colour as it lies over the material.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Tint {
    pub colour: Rgb,
    pub opacity: f32,
    /// What it comes to over the material's extreme.
    pub ground: Rgb,
}

impl SeeThrough {
    pub const ALL: [Self; 3] = [Self::Frame, Self::Lists, Self::Everything];

    pub fn id(self) -> &'static str {
        match self {
            Self::Frame => "frame",
            Self::Lists => "lists",
            Self::Everything => "everything",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Frame => crate::tr!(SeeThroughFrame),
            Self::Lists => crate::tr!(SeeThroughLists),
            Self::Everything => crate::tr!(SeeThroughEverything),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Frame => crate::tr!(SeeThroughFrameHint),
            Self::Lists => crate::tr!(SeeThroughListsHint),
            Self::Everything => crate::tr!(SeeThroughEverythingHint),
        }
    }
}

/// A value of `theme.json` that names none of the choices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownChoiceError {
    key: &'static str,
    value: String,
    known: Vec<&'static str>,
}

impl fmt::Display for UnknownChoiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {:?} is not one of {}",
            self.key,
            self.value,
            self.known.join(", ")
        )
    }
}

impl std::error::Error for UnknownChoiceError {}

impl FromStr for WindowMaterial {
    type Err = UnknownChoiceError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|material| material.id() == s)
            .ok_or_else(|| UnknownChoiceError {
                key: "window_material",
                value: s.to_owned(),
                known: Self::ALL.map(Self::id).to_vec(),
            })
    }
}

impl FromStr for SeeThrough {
    type Err = UnknownChoiceError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|reach| reach.id() == s)
            .ok_or_else(|| UnknownChoiceError {
                key: "see_through",
                value: s.to_owned(),
                known: Self::ALL.map(Self::id).to_vec(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Preset;

    const WINDOWS_10: Desktop = Desktop::Windows { build: 19045 };
    const WINDOWS_11: Desktop = Desktop::Windows { build: 22621 };

    fn working(desktop: Desktop) -> Vec<WindowMaterial> {
        WindowMaterial::ALL
            .into_iter()
            .filter(|material| material.works_on(desktop))
            .collect()
    }

    #[test]
    fn each_desktop_gets_what_it_can_draw() {
        use WindowMaterial::*;
        assert_eq!(working(WINDOWS_11), WindowMaterial::ALL);
        // Windows 11 before 22H2 has no way to ask for its own materials.
        assert_eq!(
            working(Desktop::Windows { build: 22000 }),
            [Off, Glass, Frosted]
        );
        assert_eq!(working(WINDOWS_10), [Off, Glass, Frosted]);
        assert_eq!(working(Desktop::Windows { build: 0 }), [Off]);
        assert_eq!(working(Desktop::MacOs), [Off, Glass, Frosted]);
        assert_eq!(
            working(Desktop::Linux { blurs: true }),
            [Off, Glass, Frosted]
        );
        assert_eq!(working(Desktop::Linux { blurs: false }), [Off]);
        assert_eq!(working(Desktop::Web), [Off]);
    }

    #[test]
    fn a_greyed_choice_always_has_its_reason() {
        for desktop in [
            WINDOWS_10,
            WINDOWS_11,
            Desktop::MacOs,
            Desktop::Linux { blurs: true },
            Desktop::Linux { blurs: false },
        ] {
            let greyed = WindowMaterial::listed(desktop)
                .iter()
                .any(|material| !material.works_on(desktop));
            assert_eq!(
                WindowMaterial::missing(desktop).is_some(),
                greyed,
                "{desktop:?}"
            );
        }
    }

    #[test]
    fn whatever_works_is_listed() {
        for desktop in [
            WINDOWS_10,
            WINDOWS_11,
            Desktop::MacOs,
            Desktop::Linux { blurs: true },
            Desktop::Linux { blurs: false },
        ] {
            let listed = WindowMaterial::listed(desktop);
            for material in working(desktop) {
                assert!(listed.contains(&material), "{material:?} on {desktop:?}");
            }
        }
        assert!(WindowMaterial::listed(Desktop::Web).is_empty());
    }

    #[test]
    fn ids_round_trip_and_others_are_refused() {
        for material in WindowMaterial::ALL {
            assert_eq!(material.id().parse(), Ok(material));
        }
        for reach in SeeThrough::ALL {
            assert_eq!(reach.id().parse(), Ok(reach));
        }
        assert!("vibrancy".parse::<WindowMaterial>().is_err());
        assert!("half".parse::<SeeThrough>().is_err());
    }

    /// Text stays readable in every theme over anything on the desktop.
    #[test]
    fn every_theme_keeps_its_text_over_every_material() {
        for preset in Preset::ALL {
            let palette = preset.palette();
            for material in WindowMaterial::ALL {
                let Some(tint) = material.tint(&palette, preset.is_dark()) else {
                    assert_eq!(material, WindowMaterial::Off, "{}", preset.id());
                    continue;
                };
                assert!((0.30..1.0).contains(&tint.opacity));
                let small = if material == WindowMaterial::Glass {
                    3.0
                } else {
                    4.5
                };
                for (ink, floor) in [
                    (palette.foreground, 4.5),
                    (palette.muted_foreground, 4.5),
                    (palette.subtle_foreground, small),
                    (palette.primary, small),
                ] {
                    // Over the extreme, and over nothing at all.
                    for ground in [tint.ground, tint.colour] {
                        assert!(
                            ink.contrast(ground) >= floor,
                            "{}: {ink} on {ground} over {material:?}",
                            preset.id()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn frosted_shows_less_than_glass() {
        for preset in Preset::ALL {
            let palette = preset.palette();
            let opacity = |material: WindowMaterial| {
                material.tint(&palette, preset.is_dark()).unwrap().opacity
            };
            assert!(opacity(WindowMaterial::Frosted) > opacity(WindowMaterial::Glass));
        }
    }

    #[test]
    fn a_palette_without_contrast_to_spare_stays_solid() {
        let mut palette = Preset::ClassicDark.palette();
        palette.subtle_foreground = palette.sidebar;
        assert_eq!(WindowMaterial::Glass.tint(&palette, true), None);
        assert_eq!(WindowMaterial::Mica.tint(&palette, true), None);
    }

    #[test]
    fn the_material_follows_the_theme_not_the_system() {
        for dark in [true, false] {
            let backdrop = WindowMaterial::Mica.backdrop(dark);
            assert_eq!(backdrop.dark, Some(dark));
            assert!(!backdrop.acrylic);
        }
        let acrylic = WindowMaterial::Acrylic.backdrop(true);
        assert!(acrylic.acrylic);
        assert_ne!(acrylic.appearance, Appearance::Opaque);
        assert_eq!(WindowMaterial::Off.backdrop(true), Backdrop::default());
    }
}
