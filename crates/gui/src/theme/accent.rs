//! The accent: the one colour that marks what is yours and what is active.
//!
//! An accent is not a preset. It moves three roles — `primary`, `ring` and
//! `message_sent` — and leaves every surface and ink where the preset put
//! them, so it is written to `theme.json` as plain colour overrides and needs
//! no key of its own: the file a user hand-edits and the picker in Settings
//! describe the same thing.
//!
//! [`Accent::System`] is the exception. Its colour belongs to the computer
//! and can change at any time, so the file says that it is followed
//! ([`super::config::SYSTEM_ACCENT`]) and never what it was.
//!
//! Each accent carries a dark and a light pair, chosen against the Classic
//! surfaces so that accent text clears AA on every surface, text on the
//! accent clears AA, and message text on a sent bubble clears 7:1. The tests
//! below hold every pair to that, against every preset of its brightness.

use super::palette::{Palette, Rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accent {
    /// The messenger green. The default, and what every chat looks like on
    /// the phone.
    Green,
    /// Velo's own violet, from the logo.
    Violet,
    /// The logo's ultramarine.
    Blue,
    /// The logo's coral.
    Coral,
    /// The colour chosen for the whole computer, which is the one held here.
    System(Rgb),
}

/// One accent at one brightness.
struct Pair {
    primary: u32,
    sent: u32,
}

impl Pair {
    /// A pair in `colour`'s hue, as strong as it is up to the strength of
    /// Velo's own accents, and at the lightness they share.
    ///
    /// Taking only those two is what makes any colour safe: contrast is
    /// decided by lightness, so white, black or a pure yellow cannot make
    /// text unreadable. A grey has next to no chroma and stays a grey.
    fn in_tune_with(colour: Rgb, dark: bool) -> Self {
        let (chroma, hue) = chroma_and_hue(colour);
        let (primary, sent) = if dark {
            ((0.72, chroma.min(0.18)), (0.36, (chroma * 0.7).min(0.12)))
        } else {
            // With little colour to tell a pale bubble from the wallpaper, it
            // has to be a shade darker instead.
            let tint = (chroma * 0.3).min(0.045);
            ((0.5, chroma.min(0.22)), (0.895 + tint * 0.9, tint))
        };
        Self {
            primary: from_oklch(primary.0, primary.1, hue).0,
            sent: from_oklch(sent.0, sent.1, hue).0,
        }
    }
}

/// The OKLCH chroma of `colour`, and its hue in radians.
fn chroma_and_hue(colour: Rgb) -> (f32, f32) {
    let channel = |shift: u32| {
        let c = ((colour.0 >> shift) & 0xff) as f32 / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (channel(16), channel(8), channel(0));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (a.hypot(b), b.atan2(a))
}

/// OKLCH to sRGB, giving up chroma until the colour is one a screen can show:
/// clipping the channels instead would move its lightness.
fn from_oklch(lightness: f32, chroma: f32, hue: f32) -> Rgb {
    let linear = |chroma: f32| {
        let (a, b) = (chroma * hue.cos(), chroma * hue.sin());
        let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ]
    };
    let shown = |chroma: f32| {
        linear(chroma)
            .iter()
            .all(|c| (-0.000_1..=1.000_1).contains(c))
    };
    let (mut low, mut high) = (0.0, chroma);
    if shown(chroma) {
        low = chroma;
    } else {
        for _ in 0..16 {
            let mid = (low + high) * 0.5;
            if shown(mid) {
                low = mid;
            } else {
                high = mid;
            }
        }
    }
    let [r, g, b] = linear(low).map(|c| {
        let c = c.clamp(0.0, 1.0);
        let c = if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (c * 255.0).round() as u8
    });
    Rgb::new(u32::from_be_bytes([0, r, g, b]))
}

impl Accent {
    /// Velo's own accents. The system's is offered beside them, where there
    /// is one.
    pub const ALL: [Self; 4] = [Self::Green, Self::Violet, Self::Blue, Self::Coral];

    pub fn id(self) -> &'static str {
        match self {
            Self::Green => "green",
            Self::Violet => "violet",
            Self::Blue => "blue",
            Self::Coral => "coral",
            Self::System(_) => "system",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Green => "Green",
            Self::Violet => "Velo violet",
            Self::Blue => "Ultramarine",
            Self::Coral => "Coral",
            Self::System(_) => crate::tr!(AccentAutomatic),
        }
    }

    fn pair(self, dark: bool) -> Pair {
        let (primary, sent) = match (self, dark) {
            (Self::Green, true) => (0x21c063, 0x144d37),
            (Self::Green, false) => (0x017561, 0xd9fdd3),
            (Self::Violet, true) => (0xa48bff, 0x3b2d7a),
            (Self::Violet, false) => (0x5b3fd9, 0xe8e2ff),
            (Self::Blue, true) => (0x7d90ff, 0x1d2f78),
            (Self::Blue, false) => (0x2f45d8, 0xdde4ff),
            (Self::Coral, true) => (0xff8aa5, 0x6a2438),
            (Self::Coral, false) => (0xc2185b, 0xffe0e9),
            (Self::System(colour), dark) => return Pair::in_tune_with(colour, dark),
        };
        Pair { primary, sent }
    }

    /// The accent's colour itself, for a swatch.
    pub fn swatch(self, dark: bool) -> Rgb {
        Rgb::new(self.pair(dark).primary)
    }

    /// Paint `palette` with this accent.
    pub fn apply(self, palette: &mut Palette, dark: bool) {
        let pair = self.pair(dark);
        palette.primary = Rgb::new(pair.primary);
        palette.ring = Rgb::new(pair.primary);
        palette.message_sent = Rgb::new(pair.sent);
    }

    /// Which of Velo's own accents `palette` is wearing, if any. A
    /// preset with an accent of its own, or a hand-edited colour, is none.
    pub fn of(palette: &Palette, dark: bool) -> Option<Self> {
        Self::ALL.into_iter().find(|accent| {
            let pair = accent.pair(dark);
            palette.primary == Rgb::new(pair.primary) && palette.message_sent == Rgb::new(pair.sent)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Preset;

    fn contrast(a: Rgb, b: Rgb) -> f32 {
        let (x, y) = (a.luminance(), b.luminance());
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Colours a computer might be set to: every hue from faint to pure and
    /// from near black to near white, the greys between them, and the ends.
    fn system_colours() -> Vec<Rgb> {
        const STEPS: [u32; 8] = [0x00, 0x08, 0x40, 0x78, 0x80, 0xc0, 0xf8, 0xff];
        let mut colours = Vec::new();
        for r in STEPS {
            for g in STEPS {
                for b in STEPS {
                    colours.push(Rgb::new((r << 16) | (g << 8) | b));
                }
            }
        }
        // Windows' default blue, yellow gold and grey; macOS' multicolour blue.
        colours.extend([0x0078d4, 0xffb900, 0x767676, 0x007aff].map(Rgb::new));
        colours
    }

    #[test]
    fn every_accent_is_legible_on_the_classic_presets() {
        for preset in [Preset::ClassicDark, Preset::ClassicLight] {
            let dark = preset.is_dark();
            let system = system_colours().into_iter().map(Accent::System);
            for accent in Accent::ALL.into_iter().chain(system) {
                let mut p = preset.palette();
                accent.apply(&mut p, dark);
                for surface in [p.background, p.sidebar, p.secondary, p.elevated] {
                    let ratio = contrast(p.primary, surface);
                    assert!(
                        ratio >= 4.5,
                        "{accent:?} on {}: accent text {ratio:.2}:1",
                        preset.id()
                    );
                }
                let ink = contrast(p.on(p.primary), p.primary);
                assert!(ink >= 4.5, "{accent:?} on {}: ink {ink:.2}:1", preset.id());
                let bubble = contrast(p.foreground, p.message_sent);
                assert!(
                    bubble >= 7.0,
                    "{accent:?} on {}: bubble text {bubble:.2}:1",
                    preset.id()
                );
            }
        }
    }

    #[test]
    fn an_applied_accent_is_recognised_and_green_is_the_classic_default() {
        for preset in [Preset::ClassicDark, Preset::ClassicLight] {
            let dark = preset.is_dark();
            assert_eq!(Accent::of(&preset.palette(), dark), Some(Accent::Green));
            for accent in Accent::ALL {
                let mut p = preset.palette();
                accent.apply(&mut p, dark);
                assert_eq!(Accent::of(&p, dark), Some(accent));
            }
        }
    }

    /// The same floors the presets' own ticks are held to.
    #[test]
    fn ticks_read_on_a_bubble_in_any_system_accent() {
        use crate::theme::palette::{
            DELIVERED_TICK_CONTRAST, READ_TICK_CONTRAST, READ_TICK_SEPARATION,
        };
        for preset in [Preset::ClassicDark, Preset::ClassicLight] {
            for colour in system_colours().into_iter().step_by(5) {
                let mut p = preset.palette();
                Accent::System(colour).apply(&mut p, preset.is_dark());
                let delivered = p.bubble_tick();
                let read = p.read_tick(p.message_sent, delivered);
                assert!(contrast(delivered, p.message_sent) >= DELIVERED_TICK_CONTRAST);
                assert!(contrast(read, p.message_sent) >= READ_TICK_CONTRAST);
                assert!(
                    read.distance(delivered) >= READ_TICK_SEPARATION,
                    "{colour} on {}: read {read}, delivered {delivered}",
                    preset.id()
                );
            }
        }
    }

    #[test]
    fn a_quote_reads_on_a_bubble_in_any_accent() {
        for preset in [Preset::ClassicDark, Preset::ClassicLight] {
            let system = system_colours().into_iter().step_by(5).map(Accent::System);
            for accent in Accent::ALL.into_iter().chain(system) {
                let mut p = preset.palette();
                accent.apply(&mut p, preset.is_dark());
                for speaker in p.speakers {
                    let tile = p.quote_tile(p.message_sent, speaker);
                    let ground = p.message_sent.mix(tile.wash, tile.rest);
                    for ink in [tile.name, tile.words] {
                        let ratio = contrast(ink, ground);
                        assert!(
                            ratio >= 4.5,
                            "{accent:?} on {}: {ink} is {ratio:.2}:1",
                            preset.id()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_system_accent_keeps_its_hue_and_a_grey_stays_grey() {
        for dark in [true, false] {
            for colour in system_colours() {
                let (chroma, hue) = chroma_and_hue(colour);
                let pair = Accent::System(colour).pair(dark);
                for shown in [pair.primary, pair.sent].map(Rgb::new) {
                    let (shown_chroma, shown_hue) = chroma_and_hue(shown);
                    if chroma < 0.001 {
                        assert!(shown_chroma < 0.001, "{colour} became {shown}");
                    } else if chroma > 0.08 {
                        // Rounding to whole channels moves a pale hue a little.
                        let apart = (shown_hue - hue).cos();
                        assert!(apart > 0.98, "{colour} became {shown}");
                    }
                }
            }
        }
    }
}
