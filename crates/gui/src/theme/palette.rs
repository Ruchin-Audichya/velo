//! The product palette and its built-in presets.
//!
//! A [`Palette`] is the complete set of colour roles the product draws with,
//! held as plain sRGB values so it can be read from and written back to
//! `theme.json`. Nothing here decides *where* a colour is used — that is
//! [`super::apply`]'s job, which projects a palette onto gpui-component's
//! `Theme` plus the product-only roles in [`super::ProductTheme`].
//!
//! Presets are the fallback floor: a palette is always a preset with zero or
//! more overrides on top, so a missing or malformed key can never leave a role
//! undefined.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// An sRGB colour as it appears in `theme.json`.
///
/// Kept as a `u32` rather than an `Hsla` so a round trip through the config
/// file returns the same string the user typed. Conversion to gpui's `Hsla`
/// happens once, at apply time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u32);

impl Rgb {
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// Blend towards `other` by `t` in `0.0..=1.0`, per channel.
    ///
    /// Used to derive the handful of roles that are a fixed relationship to
    /// another role rather than an independent design decision (a hover state,
    /// a translucent-looking tint over a known background). Deriving them keeps
    /// a custom `theme.json` coherent: overriding `primary` moves its hover
    /// with it instead of leaving a stale hand-picked value behind.
    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let channel = |shift: u32| {
            let a = ((self.0 >> shift) & 0xff) as f32;
            let b = ((other.0 >> shift) & 0xff) as f32;
            (a + (b - a) * t).round().clamp(0.0, 255.0) as u32
        };
        Self((channel(16) << 16) | (channel(8) << 8) | channel(0))
    }

    /// Relative luminance per WCAG 2.1, used to pick a readable foreground.
    pub fn luminance(self) -> f32 {
        let channel = |shift: u32| {
            let c = (((self.0 >> shift) & 0xff) as f32) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    /// The WCAG 2.1 contrast ratio between two colours.
    pub fn contrast(self, other: Self) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// How far apart two colours are in sRGB, as the straight distance
    /// between their channel values.
    ///
    /// Luminance contrast alone would call a blue and a grey of the same
    /// lightness identical, which is the wrong answer for two small icons
    /// whose only difference is hue.
    pub fn distance(self, other: Self) -> f32 {
        let channel = |shift: u32| {
            let a = ((self.0 >> shift) & 0xff) as f32;
            let b = ((other.0 >> shift) & 0xff) as f32;
            a - b
        };
        let (r, g, b) = (channel(16), channel(8), channel(0));
        (r * r + g * g + b * b).sqrt()
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:06x}", self.0 & 0x00ff_ffff)
    }
}

/// Rejects anything that is not `#rgb` or `#rrggbb`, so a typo falls back to
/// the preset value instead of silently rendering black.
impl FromStr for Rgb {
    type Err = ParseColorError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let hex = s.strip_prefix('#').ok_or(ParseColorError)?;
        let value = u32::from_str_radix(hex, 16).map_err(|_| ParseColorError)?;
        match hex.len() {
            // #rgb expands each nibble, matching CSS.
            3 => {
                let expand = |nibble: u32| (nibble << 4) | nibble;
                Ok(Self(
                    (expand((value >> 8) & 0xf) << 16)
                        | (expand((value >> 4) & 0xf) << 8)
                        | expand(value & 0xf),
                ))
            }
            6 => Ok(Self(value)),
            _ => Err(ParseColorError),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseColorError;

impl fmt::Display for ParseColorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected a colour like \"#7aa2f7\" or \"#7af\"")
    }
}

impl std::error::Error for ParseColorError {}

impl Serialize for Rgb {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        raw.parse().map_err(serde::de::Error::custom)
    }
}

/// Every colour role the product draws with.
///
/// Roles are named for what they mean, not where they sit: `elevated` is "a
/// surface above a card", not "the popover background", so the same value can
/// serve a popover, a menu and a title bar without three keys drifting apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    /// Deepest surface: the conversation pane.
    pub background: Rgb,
    /// Panel surface: sidebar, headers, composer chrome.
    pub sidebar: Rgb,
    /// Card surface sitting on a panel: search field, call card, chips.
    pub secondary: Rgb,
    /// Elevated surface: popovers, menus, title bar, incoming bubbles.
    pub elevated: Rgb,

    /// Body text.
    pub foreground: Rgb,
    /// Secondary text that must still be comfortably readable.
    pub muted_foreground: Rgb,
    /// Metadata and monospace detail — timestamps, counters, hints.
    pub subtle_foreground: Rgb,
    /// Dimmest ink: shortcut chrome, drag handles, disabled glyphs.
    pub faint_foreground: Rgb,

    pub border: Rgb,
    /// Row hover.
    pub list_hover: Rgb,
    /// Selected row.
    pub list_active: Rgb,

    /// Principal action and selection emphasis.
    pub primary: Rgb,
    /// Keyboard focus ring. Deliberately distinct from `primary` so focus
    /// never reads as selection.
    pub ring: Rgb,
    pub danger: Rgb,
    pub warning: Rgb,
    pub success: Rgb,
    pub info: Rgb,

    /// The wash a fullscreen picture sits on, and the ink that reads on it.
    ///
    /// Its own pair rather than a surface and an `on()` call: the point of a
    /// viewer's ground is that *nothing* competes with the picture, so it is
    /// near-black in every preset including the light one — which makes it
    /// the one place where the theme's own inks are the wrong answer. Tokens
    /// all the same, so a hand-edited `theme.json` can move them and nothing
    /// in a component is a literal.
    pub scrim: Rgb,
    pub on_scrim: Rgb,

    /// Outgoing bubble.
    pub message_sent: Rgb,
    /// Incoming bubble.
    pub message_received: Rgb,

    /// Hues assigned to people — group senders, avatars, active speakers.
    ///
    /// Order is part of the contract: an identity maps to an index, so
    /// reordering repaints everyone. Extending the end is safe.
    ///
    /// Not in `PALETTE_KEYS`, deliberately, so a `theme.json` cannot move
    /// them. Every other role is one colour with a name; this is a ramp whose
    /// meaning is the *set*: seven hues that have to stay apart from each
    /// other, and legible on both grounds. An override table that hands
    /// out one slot at a time is a way to break that one entry at a time.
    /// Changing the ramp is changing the preset.
    pub speakers: [Rgb; 7],
}

/// Contrast a delivered tick must clear against the sent bubble. The dull
/// tick is drawn in the bubble's own hue, and thin strokes below this fade
/// on the dark presets.
pub(super) const DELIVERED_TICK_CONTRAST: f32 = 4.0;

/// Contrast a read tick must clear against the surface it sits on. WCAG AA
/// for text; the ticks are small enough that the 3:1 graphics floor leaves
/// them hard to pick out.
pub(super) const READ_TICK_CONTRAST: f32 = 4.5;

/// Contrast a link must clear against its bubble: more than WCAG AA for text, because
/// the site it leads to is what a reader has to check.
const LINK_CONTRAST: f32 = 6.;
/// What it keeps in a theme whose own text does not reach that: WCAG AA.
#[cfg(test)]
const LINK_CONTRAST_FLOOR: f32 = 4.5;

/// How far, in sRGB channel distance, a read tick has to sit from the
/// delivered tick. Both are double ticks, so at icon size the colour is the
/// only thing separating "delivered" from "read".
pub(super) const READ_TICK_SEPARATION: f32 = 80.0;

/// Mix `colour` toward `target` only as far as `floor` requires against
/// `ground`.
fn lift_to_contrast(colour: Rgb, target: Rgb, ground: Rgb, floor: f32) -> Rgb {
    if colour.contrast(ground) >= floor || target.contrast(ground) < floor {
        return colour;
    }
    let mut low = 0.0_f32;
    let mut high = 1.0_f32;
    for _ in 0..16 {
        let mid = (low + high) * 0.5;
        if colour.mix(target, mid).contrast(ground) >= floor {
            high = mid;
        } else {
            low = mid;
        }
    }
    colour.mix(target, high)
}

/// Lighten `colour` in its own hue only as far as `floor` requires against a
/// dark `ground`: brighter first, and paler only when that is not enough.
fn lighten_to_contrast(colour: Rgb, ground: Rgb, floor: f32) -> Rgb {
    let channel = |shift: u32| ((colour.0 >> shift) & 0xff) as f32;
    let (r, g, b) = (channel(16), channel(8), channel(0));
    let peak = r.max(g).max(b).max(1.0);
    let scale = |c: f32| (c * 255.0 / peak).round() as u32;
    let vivid = Rgb((scale(r) << 16) | (scale(g) << 8) | scale(b));
    if vivid.contrast(ground) >= floor {
        lift_to_contrast(colour, vivid, ground, floor)
    } else {
        lift_to_contrast(vivid, Rgb(0xffffff), ground, floor)
    }
}

/// Pull a colour away from its own mean, clamped to the sRGB cube.
fn saturate(colour: Rgb, amount: f32) -> Rgb {
    let channel = |shift: u32| ((colour.0 >> shift) & 0xff) as f32;
    let (r, g, b) = (channel(16), channel(8), channel(0));
    let mean = (r + g + b) / 3.0;
    let adjust = |c: f32| (mean + (c - mean) * amount).round().clamp(0.0, 255.0) as u32;
    Rgb((adjust(r) << 16) | (adjust(g) << 8) | adjust(b))
}

/// The contrast every word on a quote's tile has.
const QUOTE_CONTRAST: f32 = 4.5;

/// The colours of the tile in a reply that holds the message it answers.
///
/// The tile is a wash over the bubble rather than a colour of its own, so it
/// belongs to a sent, a received and a see-through bubble alike.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuoteTile {
    pub wash: Rgb,
    /// How much of the wash is laid on: at rest, under the pointer, pressed.
    pub rest: f32,
    pub hover: f32,
    pub pressed: f32,
    /// The writer's colour, light or dark enough to read on the tile.
    pub name: Rgb,
    pub words: Rgb,
    /// The words once the tile is under the pointer, where it is stronger.
    pub words_hover: Rgb,
}

impl Palette {
    /// The tile on a bubble of the colour `ground`, naming a writer whose
    /// colour is `speaker`.
    pub fn quote_tile(&self, ground: Rgb, speaker: Rgb) -> QuoteTile {
        let light_ink = self.foreground.luminance() > ground.luminance();
        let (wash, [rest, hover, pressed], limit) = if light_ink {
            (Rgb(0xffffff), [0.08, 0.14, 0.20], Rgb(0xffffff))
        } else {
            (self.foreground, [0.06, 0.12, 0.17], Rgb(0))
        };
        let tile = ground.mix(wash, rest);
        let hovered = ground.mix(wash, hover);
        // At rest first, so that a tile too strong under the pointer for any
        // ink cannot cost the contrast it has the rest of the time.
        let lift = |colour, target| {
            let colour = lift_to_contrast(colour, target, tile, QUOTE_CONTRAST);
            lift_to_contrast(colour, target, hovered, QUOTE_CONTRAST)
        };
        let words_hover = lift(self.foreground, limit);
        QuoteTile {
            wash,
            rest,
            hover,
            pressed,
            name: lift(speaker, words_hover),
            words: lift_to_contrast(self.muted_foreground, words_hover, tile, QUOTE_CONTRAST),
            words_hover,
        }
    }

    /// The quiet ink a tick uses on an outgoing bubble: the bubble colour
    /// lifted toward the body ink until it clears the delivered-tick floor,
    /// so the dull tick stays visible. Shared by the bubble's timestamp and
    /// its delivered ticks.
    pub fn bubble_tick(&self) -> Rgb {
        let quiet = self.message_sent.mix(self.foreground, 0.55);
        lift_to_contrast(
            quiet,
            self.on(self.message_sent),
            self.message_sent,
            DELIVERED_TICK_CONTRAST,
        )
    }

    /// The ink for links and mentions on a bubble whose fill is `ground`:
    /// the accent, lifted toward the body ink only as far as reading needs.
    pub fn bubble_link(&self, ground: Rgb) -> Rgb {
        lift_to_contrast(self.primary, self.on(ground), ground, LINK_CONTRAST)
    }

    /// The ink for a read (double) tick drawn on `ground`.
    ///
    /// Read and delivered are both double ticks, so the step to read is told
    /// by colour alone. `delivered` is the ink the same tick was drawn in
    /// before, passed in so the choice is measured against what the eye saw.
    /// The search starts from `info`, `ring` and `primary`, tries small
    /// saturation and mix-to-readable steps, keeps only colours that clear
    /// [`READ_TICK_CONTRAST`] on `ground` and [`READ_TICK_SEPARATION`] from
    /// `delivered`, and picks the least adjusted one. That turns the blue
    /// tick pale on a blue sent bubble and deep blue on a pale one without
    /// introducing a colour outside the palette.
    pub fn read_tick(&self, ground: Rgb, delivered: Rgb) -> Rgb {
        let target = self.on(ground);
        let candidates = [self.info, self.ring, self.primary];
        let mut best: Option<(Rgb, f32)> = None;
        let mut widest = target;
        let mut widest_separation = f32::MIN;
        for candidate in candidates {
            for saturation_step in 0..=10 {
                let start = if saturation_step == 0 {
                    candidate
                } else {
                    saturate(candidate, 1.0 + saturation_step as f32 * 0.05)
                };
                for mix_step in 0..=40 {
                    let t = mix_step as f32 / 40.0;
                    let colour = start.mix(target, t);
                    if colour.contrast(ground) < READ_TICK_CONTRAST {
                        continue;
                    }
                    let separation = colour.distance(delivered);
                    if separation > widest_separation {
                        widest = colour;
                        widest_separation = separation;
                    }
                    if separation < READ_TICK_SEPARATION {
                        continue;
                    }
                    let cost = t + saturation_step as f32 * 0.05 * 0.5;
                    let better = match best {
                        Some((_, best_cost)) => cost < best_cost - 1e-6,
                        None => true,
                    };
                    if better {
                        best = Some((colour, cost));
                    }
                }
            }
        }
        best.map_or(widest, |(colour, _)| colour)
    }

    /// The read tick over a picture: the one on a sent bubble, `sent`, in the
    /// same hue and only as much lighter as the dark `ground` there needs.
    ///
    /// Some presets draw it nearly white on their bubble, where the dull
    /// delivered tick sets it apart. Over a picture `delivered` is light too,
    /// so those take the hue of `info` instead, a little stronger if needed.
    pub fn picture_read_tick(&self, sent: Rgb, ground: Rgb, delivered: Rgb) -> Rgb {
        [sent, self.info, saturate(self.info, 1.25)]
            .into_iter()
            .map(|ink| lighten_to_contrast(ink, ground, READ_TICK_CONTRAST))
            .find(|ink| {
                ink.contrast(ground) >= READ_TICK_CONTRAST
                    && ink.distance(delivered) >= READ_TICK_SEPARATION
            })
            .unwrap_or_else(|| self.read_tick(ground, delivered))
    }

    /// The foreground that reads on `surface`, chosen by *measuring* both
    /// candidates rather than by guessing from the surface alone.
    ///
    /// A single luminance threshold assumes the two inks sit either side of
    /// it, and in the light preset they do not: `foreground` is a dark navy
    /// and `primary` is a mid-tone green, so a surface below the threshold
    /// picked the ink it shared a luminance with — about 1.8:1, which is not
    /// text. Comparing the two is the same amount of arithmetic and cannot be
    /// wrong for a palette nobody has checked by hand.
    pub fn on(&self, surface: Rgb) -> Rgb {
        let against = |ink: Rgb| {
            let (a, b) = (ink.luminance(), surface.luminance());
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        if against(self.background) >= against(self.foreground) {
            self.background
        } else {
            self.foreground
        }
    }

    /// The stable hue for an identity, so the same person keeps their colour
    /// across the member list, their bubbles and the call grid.
    ///
    /// An address may name the device a message came from (`user:7@server`).
    /// That part is left out, or one person changes colour between devices.
    pub fn speaker(&self, identity: &str) -> Rgb {
        let (user, server) = identity.split_at(identity.find('@').unwrap_or(identity.len()));
        let user = if server.is_empty() {
            user
        } else {
            user.split([':', '.']).next().unwrap_or(user)
        };
        // FNV-1a over the raw bytes: order-sensitive and stable across runs,
        // which `DefaultHasher` is explicitly not.
        let hash = user
            .bytes()
            .chain(server.bytes())
            .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
            });
        self.speakers[(hash % self.speakers.len() as u64) as usize]
    }
}

/// A named starting point a `theme.json` can `extends`.
///
/// The shared prefix is the themes' actual published names, not stutter:
/// shortening them to `Night`/`Storm`/`Light` would go ambiguous the moment a
/// preset from another family lands, and the strings in `id()` have to stay
/// `tokyo-night*` regardless because they are what users write in the file.
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    /// The product default: the familiar messenger look — deep blue-grey
    /// surfaces, a green accent, green sent bubbles.
    #[default]
    ClassicDark,
    /// Its light counterpart: white panels, pale green sent bubbles.
    ClassicLight,
    /// Neutral near-black surfaces and one ultramarine accent, after Signal
    /// Desktop's dark theme.
    UltramarineDark,
    /// Its light counterpart.
    UltramarineLight,
    Graphite,
    TokyoNight,
    TokyoNightStorm,
    TokyoNightLight,
    AmoledBlack,
    AmoledCrimson,
    OneDark,
    Dracula,
    CatppuccinMocha,
    CatppuccinLatte,
    Nord,
    GruvboxDark,
    RosePine,
    GitHubDark,
    GitHubLight,
    Monokai,
    SolarizedDark,
    SolarizedLight,
    MidnightBlue,
    DiscordDark,
    MirrorGlass,
    LiquidGlassDark,
    LiquidGlassLight,
    ClearDark,
    ClearLight,
}

impl Preset {
    /// Every preset, in the order Settings offers them.
    pub const ALL: [Self; 29] = [
        Self::ClassicDark,
        Self::ClassicLight,
        Self::UltramarineDark,
        Self::UltramarineLight,
        Self::Graphite,
        Self::TokyoNight,
        Self::TokyoNightStorm,
        Self::TokyoNightLight,
        Self::AmoledBlack,
        Self::AmoledCrimson,
        Self::OneDark,
        Self::Dracula,
        Self::CatppuccinMocha,
        Self::CatppuccinLatte,
        Self::Nord,
        Self::GruvboxDark,
        Self::RosePine,
        Self::GitHubDark,
        Self::GitHubLight,
        Self::Monokai,
        Self::SolarizedDark,
        Self::SolarizedLight,
        Self::MidnightBlue,
        Self::DiscordDark,
        Self::MirrorGlass,
        Self::LiquidGlassDark,
        Self::LiquidGlassLight,
        Self::ClearDark,
        Self::ClearLight,
    ];

    /// The value written to `extends`.
    pub fn id(self) -> &'static str {
        match self {
            Self::ClassicDark => "classic-dark",
            Self::ClassicLight => "classic-light",
            Self::UltramarineDark => "ultramarine-dark",
            Self::UltramarineLight => "ultramarine-light",
            Self::Graphite => "graphite",
            Self::TokyoNight => "tokyo-night",
            Self::TokyoNightStorm => "tokyo-night-storm",
            Self::TokyoNightLight => "tokyo-night-light",
            Self::AmoledBlack => "amoled-black",
            Self::AmoledCrimson => "amoled-crimson",
            Self::OneDark => "one-dark",
            Self::Dracula => "dracula",
            Self::CatppuccinMocha => "catppuccin-mocha",
            Self::CatppuccinLatte => "catppuccin-latte",
            Self::Nord => "nord",
            Self::GruvboxDark => "gruvbox-dark",
            Self::RosePine => "rose-pine",
            Self::GitHubDark => "github-dark",
            Self::GitHubLight => "github-light",
            Self::Monokai => "monokai",
            Self::SolarizedDark => "solarized-dark",
            Self::SolarizedLight => "solarized-light",
            Self::MidnightBlue => "midnight-blue",
            Self::DiscordDark => "discord",
            Self::MirrorGlass => "mirror-glass",
            Self::LiquidGlassDark => "liquid-glass-dark",
            Self::LiquidGlassLight => "liquid-glass-light",
            Self::ClearDark => "liquid-clear-dark",
            Self::ClearLight => "liquid-clear-light",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ClassicDark => "Velo Original",
            Self::ClassicLight => "Velo Light",
            Self::UltramarineDark => "Ultramarine Dark",
            Self::UltramarineLight => "Ultramarine Light",
            Self::Graphite => "Graphite & Sage",
            Self::TokyoNight => "Tokyo Night",
            Self::TokyoNightStorm => "Tokyo Night Storm",
            Self::TokyoNightLight => "Tokyo Night Light",
            Self::AmoledBlack => "AMOLED Black",
            Self::AmoledCrimson => "AMOLED Crimson",
            Self::OneDark => "One Dark Pro",
            Self::Dracula => "Dracula",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::CatppuccinLatte => "Catppuccin Latte",
            Self::Nord => "Nord",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::RosePine => "Rosé Pine",
            Self::GitHubDark => "GitHub Dark",
            Self::GitHubLight => "GitHub Light",
            Self::Monokai => "Monokai",
            Self::SolarizedDark => "Solarized Dark",
            Self::SolarizedLight => "Solarized Light",
            Self::MidnightBlue => "Midnight Blue",
            Self::DiscordDark => "Discord-inspired",
            Self::MirrorGlass => "Mirror Glass",
            Self::LiquidGlassDark => "Liquid Glass Dark",
            Self::LiquidGlassLight => "Liquid Glass Light",
            Self::ClearDark => "Liquid Clear Dark",
            Self::ClearLight => "Liquid Clear Light",
        }
    }

    pub fn is_liquid(self) -> bool {
        self.is_clear() || matches!(self, Self::LiquidGlassDark | Self::LiquidGlassLight)
    }

    /// Presets that are themselves a glass material.
    pub fn is_glass(self) -> bool {
        self.is_liquid() || self == Self::MirrorGlass
    }

    pub fn is_clear(self) -> bool {
        matches!(self, Self::ClearDark | Self::ClearLight)
    }

    pub fn is_dark(self) -> bool {
        !matches!(
            self,
            Self::LiquidGlassLight
                | Self::ClearLight
                | Self::TokyoNightLight
                | Self::UltramarineLight
                | Self::ClassicLight
                | Self::CatppuccinLatte
                | Self::GitHubLight
                | Self::SolarizedLight
        )
    }

    pub fn palette(self) -> Palette {
        match self {
            Self::ClassicDark => CLASSIC_DARK,
            Self::ClassicLight => CLASSIC_LIGHT,
            Self::UltramarineDark => ULTRAMARINE_DARK,
            Self::UltramarineLight => ULTRAMARINE_LIGHT,
            Self::Graphite => GRAPHITE,
            Self::TokyoNight => TOKYO_NIGHT,
            Self::TokyoNightStorm => TOKYO_NIGHT_STORM,
            Self::TokyoNightLight => TOKYO_NIGHT_LIGHT,
            Self::AmoledBlack => AMOLEDBLACK,
            Self::AmoledCrimson => AMOLEDCRIMSON,
            Self::OneDark => ONEDARK,
            Self::Dracula => DRACULA,
            Self::CatppuccinMocha => CATPPUCCINMOCHA,
            Self::CatppuccinLatte => CATPPUCCINLATTE,
            Self::Nord => NORD,
            Self::GruvboxDark => GRUVBOXDARK,
            Self::RosePine => ROSEPINE,
            Self::GitHubDark => GITHUBDARK,
            Self::GitHubLight => GITHUBLIGHT,
            Self::Monokai => MONOKAI,
            Self::SolarizedDark => SOLARIZEDDARK,
            Self::SolarizedLight => SOLARIZEDLIGHT,
            Self::MidnightBlue => MIDNIGHTBLUE,
            Self::DiscordDark => DISCORDDARK,
            Self::MirrorGlass => MIRROR_GLASS,
            Self::ClearDark => Palette {
                background: rgb(0x090e18),
                sidebar: rgb(0x0b1220),
                secondary: rgb(0x182436),
                elevated: rgb(0x1c283b),
                message_sent: rgb(0x06365e),
                message_received: rgb(0x101d2d),
                primary: rgb(0x9cdaff),
                ring: rgb(0x87d6ff),
                list_active: rgb(0x183f61),
                ..MIRROR_GLASS
            },
            Self::ClearLight => Palette {
                sidebar: rgb(0xf8fbff),
                elevated: rgb(0xf5f9ff),
                message_sent: rgb(0xd4edff),
                message_received: rgb(0xf9fcff),
                ..Self::LiquidGlassLight.palette()
            },
            Self::LiquidGlassDark => Palette {
                primary: rgb(0x83caff),
                message_sent: rgb(0x0c355b),
                list_active: rgb(0x21486b),
                ..MIRROR_GLASS
            },
            Self::LiquidGlassLight => Palette {
                primary: rgb(0x004e9e),
                ring: rgb(0x2871bc),
                muted_foreground: rgb(0x293c50),
                subtle_foreground: rgb(0x394f66),
                faint_foreground: rgb(0x596c80),
                danger: rgb(0xa51a32),
                message_sent: rgb(0xcce6ff),
                list_active: rgb(0xd3e9ff),
                sidebar: rgb(0xf7faff),
                border: rgb(0xc9d7e7),
                ..CLASSIC_LIGHT
            },
        }
    }
}

impl FromStr for Preset {
    type Err = UnknownPresetError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|preset| preset.id() == s)
            .ok_or_else(|| UnknownPresetError(s.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownPresetError(pub String);

impl fmt::Display for UnknownPresetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown preset \"{}\"; known presets are ", self.0)?;
        for (i, preset) in Preset::ALL.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "\"{}\"", preset.id())?;
        }
        Ok(())
    }
}

impl std::error::Error for UnknownPresetError {}

const fn rgb(value: u32) -> Rgb {
    Rgb::new(value)
}

/// The familiar messenger look, dark: the current desktop design's neutral
/// near-black greys, a bright green accent and deep green sent bubbles.
/// Sampled from the desktop app and checked against this file's contrast
/// floors, which every ink meets.
pub const CLASSIC_DARK: Palette = Palette {
    background: rgb(0x161717),
    sidebar: rgb(0x161717),
    secondary: rgb(0x242626),
    elevated: rgb(0x2e2f2f),
    foreground: rgb(0xf7f8fa),
    muted_foreground: rgb(0xc4c6c6),
    subtle_foreground: rgb(0x9fa1a1),
    faint_foreground: rgb(0x7c7e7e),
    border: rgb(0x2a2c2c),
    list_hover: rgb(0x242626),
    list_active: rgb(0x2e2f2f),
    primary: rgb(0x21c063),
    ring: rgb(0x21c063),
    danger: rgb(0xf6737f),
    warning: rgb(0xffd279),
    success: rgb(0x21c063),
    info: rgb(0x53bdeb),
    scrim: rgb(0x0b0c0c),
    on_scrim: rgb(0xf7f8fa),
    message_sent: rgb(0x144d37),
    message_received: rgb(0x242626),
    speakers: [
        rgb(0x53bdeb),
        rgb(0xff8aa8),
        rgb(0x06cf9c),
        rgb(0xffd279),
        rgb(0xa5b3ff),
        rgb(0xfc9775),
        rgb(0xe88bd0),
    ],
};

/// The familiar messenger look, light: white panels, a deep green accent
/// and pale green sent bubbles.
pub const CLASSIC_LIGHT: Palette = Palette {
    background: rgb(0xffffff),
    sidebar: rgb(0xffffff),
    secondary: rgb(0xf0f2f5),
    elevated: rgb(0xffffff),
    foreground: rgb(0x111b21),
    muted_foreground: rgb(0x3b4a54),
    subtle_foreground: rgb(0x54656f),
    faint_foreground: rgb(0x7b8a93),
    border: rgb(0xe9edef),
    list_hover: rgb(0xf5f6f6),
    list_active: rgb(0xf0f2f5),
    primary: rgb(0x017561),
    ring: rgb(0x00a884),
    danger: rgb(0xc62828),
    warning: rgb(0x7a5f00),
    success: rgb(0x017561),
    info: rgb(0x0270a3),
    scrim: rgb(0x0b141a),
    on_scrim: rgb(0xe9edef),
    message_sent: rgb(0xd9fdd3),
    message_received: rgb(0xffffff),
    speakers: [
        rgb(0x0270a3),
        rgb(0xb3261e),
        rgb(0x017561),
        rgb(0x8a5a00),
        rgb(0x6a3fc4),
        rgb(0xa8481e),
        rgb(0xa8326e),
    ],
};

/// Neutral near-black surfaces and a single ultramarine accent.
///
/// The structure is Signal Desktop's dark theme — true greys rather than a
/// tinted graphite, one strong blue that means "you" and "act here" — with
/// two values of our own: the accent used as *text* is lifted to `#6b98f4`
/// so links and selected labels pass AA on every surface, and the sent
/// bubble is the deeper `#1d4aa8`, which keeps both the message ink and the
/// dimmer in-bubble ink (timers, file sizes) legible on it.
pub const ULTRAMARINE_DARK: Palette = Palette {
    background: rgb(0x121212),
    sidebar: rgb(0x1b1b1b),
    secondary: rgb(0x262626),
    elevated: rgb(0x2e2e2e),
    foreground: rgb(0xe9e9e9),
    muted_foreground: rgb(0xc6c6c6),
    subtle_foreground: rgb(0x9a9a9a),
    faint_foreground: rgb(0x7a7a7a),
    border: rgb(0x2e2e2e),
    list_hover: rgb(0x262626),
    list_active: rgb(0x343434),
    primary: rgb(0x6b98f4),
    ring: rgb(0x6b98f4),
    danger: rgb(0xf2726a),
    warning: rgb(0xffd624),
    success: rgb(0x5fbf63),
    info: rgb(0x6b98f4),
    scrim: rgb(0x0b0b0b),
    on_scrim: rgb(0xf6f6f6),
    message_sent: rgb(0x1d4aa8),
    message_received: rgb(0x262626),
    speakers: [
        rgb(0x7aa3f6),
        rgb(0xf08a8a),
        rgb(0x6cc7a1),
        rgb(0xe8b363),
        rgb(0xc59bf2),
        rgb(0x5fc4d9),
        rgb(0xf29bc4),
    ],
};

/// The light counterpart: white and near-white surfaces, the same accent.
///
/// The sent bubble is a pale ultramarine with dark text rather than Signal's
/// solid blue: every bubble component — voice notes, documents, polls — sets
/// its ink from the theme, and a solid blue under the light theme's dark inks
/// would leave timers and file names unreadable on your own messages.
pub const ULTRAMARINE_LIGHT: Palette = Palette {
    background: rgb(0xffffff),
    sidebar: rgb(0xf6f6f6),
    secondary: rgb(0xf0f0f0),
    elevated: rgb(0xffffff),
    foreground: rgb(0x1b1b1b),
    muted_foreground: rgb(0x3b3b3b),
    subtle_foreground: rgb(0x5e5e5e),
    faint_foreground: rgb(0x848484),
    border: rgb(0xdedede),
    list_hover: rgb(0xf0f0f0),
    list_active: rgb(0xe3e9f7),
    primary: rgb(0x1f5fd6),
    ring: rgb(0x2c6bed),
    danger: rgb(0xc62828),
    warning: rgb(0x7a5f00),
    success: rgb(0x2b7a30),
    info: rgb(0x1f5fd6),
    scrim: rgb(0x0b0b0b),
    on_scrim: rgb(0xf6f6f6),
    message_sent: rgb(0xdbe6fc),
    message_received: rgb(0xf0f0f0),
    speakers: [
        rgb(0x1f5fd6),
        rgb(0xb3261e),
        rgb(0x1b7a55),
        rgb(0x8a5a00),
        rgb(0x7b3fc4),
        rgb(0x0b6e83),
        rgb(0xa8326e),
    ],
};

/// Calm graphite surfaces with sage controls and muted teal message bubbles.
pub const GRAPHITE: Palette = Palette {
    background: rgb(0x181d21),
    sidebar: rgb(0x20262b),
    secondary: rgb(0x272f34),
    elevated: rgb(0x2b3338),
    foreground: rgb(0xedf1ee),
    muted_foreground: rgb(0xaab6b2),
    // A full 1.2 step below muted, and still AA on the raised surface.
    subtle_foreground: rgb(0x96a49f),
    faint_foreground: rgb(0x77857f),
    border: rgb(0x343d42),
    list_hover: rgb(0x333d42),
    list_active: rgb(0x394b44),
    primary: rgb(0xa8c5b0),
    ring: rgb(0xa8c5b0),
    danger: rgb(0xf29b98),
    warning: rgb(0xe4bd88),
    success: rgb(0xa8c5b0),
    info: rgb(0xa9c8e5),
    scrim: rgb(0x101518),
    on_scrim: rgb(0xedf1ee),
    message_sent: rgb(0x3e5b57),
    message_received: rgb(0x2b3338),
    speakers: [
        rgb(0xa9c8e5),
        rgb(0xb4aed4),
        rgb(0x9dc6c0),
        rgb(0xa8c5b0),
        rgb(0xe4bd88),
        rgb(0xf29b98),
        rgb(0xd7b8cb),
    ],
};

/// Original Tokyo Night theme.
pub const TOKYO_NIGHT: Palette = Palette {
    background: rgb(0x16161e),
    sidebar: rgb(0x1a1b26),
    secondary: rgb(0x1f2335),
    elevated: rgb(0x24283b),

    foreground: rgb(0xc0caf5),
    muted_foreground: rgb(0xa0a6c1),
    subtle_foreground: rgb(0x868eb3),
    faint_foreground: rgb(0x656f9f),

    border: rgb(0x2f334d),
    list_hover: rgb(0x232741),
    list_active: rgb(0x292e42),

    primary: rgb(0x73daca),
    ring: rgb(0x7aa2f7),
    danger: rgb(0xf7768e),
    warning: rgb(0xff9e64),
    success: rgb(0x9ece6a),
    info: rgb(0x7dcfff),

    scrim: rgb(0x0b0d16),
    on_scrim: rgb(0xf2f4fb),
    message_sent: rgb(0x2b4d4a),
    message_received: rgb(0x24283b),

    speakers: [
        rgb(0x7aa2f7),
        rgb(0xbb9af7),
        rgb(0x7dcfff),
        rgb(0x9ece6a),
        rgb(0xff9e64),
        rgb(0xf7768e),
        rgb(0x73daca),
    ],
};

/// Tokyo Night Storm: the same hues on a lifted, bluer ground.
pub const TOKYO_NIGHT_STORM: Palette = Palette {
    background: rgb(0x1f2335),
    sidebar: rgb(0x24283b),
    secondary: rgb(0x292e42),
    elevated: rgb(0x2f344d),

    foreground: rgb(0xc0caf5),
    muted_foreground: rgb(0xafb5ce),
    subtle_foreground: rgb(0x959cc0),
    faint_foreground: rgb(0x727ca9),

    border: rgb(0x3b4261),
    list_hover: rgb(0x2c3149),
    list_active: rgb(0x343a54),

    ..TOKYO_NIGHT
};

/// Tokyo Night Light (day): the same roles inverted, for bright rooms.
pub const TOKYO_NIGHT_LIGHT: Palette = Palette {
    background: rgb(0xe1e2e7),
    sidebar: rgb(0xd0d5e3),
    secondary: rgb(0xe9e9ec),
    elevated: rgb(0xf2f3f7),

    foreground: rgb(0x1e3669),
    muted_foreground: rgb(0x3b4877),
    subtle_foreground: rgb(0x525a88),
    faint_foreground: rgb(0x6e75a5),

    border: rgb(0xc4c8da),
    list_hover: rgb(0xd6dae6),
    list_active: rgb(0xc8cddd),

    primary: rgb(0x0d6957),
    ring: rgb(0x2e7de9),
    danger: rgb(0xa73333),
    warning: rgb(0x735833),
    success: rgb(0x4c6431),
    info: rgb(0x056677),

    scrim: rgb(0x0b0d16),
    on_scrim: rgb(0xf2f4fb),
    message_sent: rgb(0xbfe6dc),
    message_received: rgb(0xf2f3f7),

    speakers: [
        rgb(0x2e7de9),
        rgb(0x9854f1),
        rgb(0x07879d),
        rgb(0x587539),
        rgb(0x8c6c3e),
        rgb(0xc64343),
        rgb(0x118c74),
    ],
};

/// A palette from the handful of colours a theme is known by; the rest are
/// derived the same way for every theme, so none is left undefined.
#[allow(clippy::too_many_arguments)]
const fn themed(
    dark: bool,
    background: u32,
    sidebar: u32,
    secondary: u32,
    elevated: u32,
    foreground: u32,
    muted: u32,
    subtle: u32,
    faint: u32,
    border: u32,
    primary: u32,
    sent: u32,
    received: u32,
    danger: u32,
    warning: u32,
    info: u32,
) -> Palette {
    Palette {
        background: rgb(background),
        sidebar: rgb(sidebar),
        secondary: rgb(secondary),
        elevated: rgb(elevated),
        foreground: rgb(foreground),
        muted_foreground: rgb(muted),
        subtle_foreground: rgb(subtle),
        faint_foreground: rgb(faint),
        border: rgb(border),
        list_hover: rgb(secondary),
        list_active: rgb(elevated),
        primary: rgb(primary),
        ring: rgb(primary),
        danger: rgb(danger),
        warning: rgb(warning),
        success: rgb(primary),
        info: rgb(info),
        scrim: rgb(if dark { 0x000000 } else { 0x0b141a }),
        on_scrim: rgb(0xf5f5f5),
        message_sent: rgb(sent),
        message_received: rgb(received),
        speakers: if dark {
            [
                rgb(0x53bdeb),
                rgb(0xff8aa8),
                rgb(0x06cf9c),
                rgb(0xffd279),
                rgb(0xa5b3ff),
                rgb(0xfc9775),
                rgb(0xe88bd0),
            ]
        } else {
            [
                rgb(0x0270a3),
                rgb(0xb3261e),
                rgb(0x017561),
                rgb(0x8a5a00),
                rgb(0x6a3fc4),
                rgb(0xa8481e),
                rgb(0xa8326e),
            ]
        },
    }
}

/// AMOLED Black: an independent adaptation of the palette's published colours.
pub const AMOLEDBLACK: Palette = themed(
    true, 0x000000, 0x000000, 0x121212, 0x1a1a1a, 0xf5f5f5, 0x9a9a9a, 0x848484, 0x676767, 0x1f1f1f,
    0x25d366, 0x0b3d2a, 0x141414, 0xff6b7a, 0xffd166, 0x4fc3f7,
);

/// AMOLED Crimson: an independent adaptation of the palette's published colours.
pub const AMOLEDCRIMSON: Palette = themed(
    true, 0x000000, 0x000000, 0x140b0c, 0x1d1012, 0xf7eeee, 0x999494, 0x837e7e, 0x656262, 0x24151a,
    0xff4d5e, 0x4a0e15, 0x141012, 0xff6b7a, 0xffd166, 0x4fc3f7,
);

/// One Dark Pro: an independent adaptation of the palette's published colours.
pub const ONEDARK: Palette = themed(
    true, 0x282c34, 0x21252b, 0x2c313a, 0x333842, 0xdcdfe4, 0xb8bbc1, 0x9fa2a8, 0x80848a, 0x3a3f4b,
    0x61afef, 0x2f4a66, 0x2c313a, 0xe68991, 0xe5c07b, 0x56b6c2,
);

/// Dracula: an independent adaptation of the palette's published colours.
pub const DRACULA: Palette = themed(
    true, 0x282a36, 0x21222c, 0x343746, 0x44475a, 0xf8f8f2, 0xd3d3d0, 0xb8b8b8, 0x949598, 0x3b3e50,
    0xcaa9fa, 0x4b3a75, 0x343746, 0xffa0a0, 0xf1fa8c, 0x8be9fd,
);

/// Catppuccin Mocha: an independent adaptation of the palette's published colours.
pub const CATPPUCCINMOCHA: Palette = themed(
    true, 0x1e1e2e, 0x191926, 0x2d2e40, 0x3d3f51, 0xe2e8f9, 0xc1c6d6, 0xa9adbe, 0x888b9c, 0x313244,
    0xcba6f7, 0x4a3d66, 0x313244, 0xf390ab, 0xf9e2af, 0x89dceb,
);

/// Catppuccin Latte: an independent adaptation of the palette's published colours.
pub const CATPPUCCINLATTE: Palette = themed(
    false, 0xeff1f5, 0xe7eaf0, 0xe0e3eb, 0xfcfcfd, 0x3a3d51, 0x4e5163, 0x606373, 0x7d808e,
    0xccd0da, 0x8036e1, 0xe8dcfc, 0xffffff, 0xc50e36, 0x8a5a00, 0x1a5ad8,
);

/// Nord: an independent adaptation of the palette's published colours.
pub const NORD: Palette = themed(
    true, 0x2e3440, 0x2b303b, 0x3b4252, 0x434c5e, 0xeceff4, 0xd5d9de, 0xb9bdc3, 0x969ba3, 0x3b4252,
    0x94c6d5, 0x3b5566, 0x3b4252, 0xe0b3b7, 0xebcb8b, 0xacc1d6,
);

/// Gruvbox Dark: an independent adaptation of the palette's published colours.
pub const GRUVBOXDARK: Palette = themed(
    true, 0x282828, 0x1f2122, 0x383533, 0x48423f, 0xf3ead3, 0xd3cbb8, 0xb6b0a0, 0x948f83, 0x3c3836,
    0xb8bb26, 0x4a4a1c, 0x3c3836, 0xfd9589, 0xfabd2f, 0x9cb7ad,
);

/// Rosé Pine: an independent adaptation of the palette's published colours.
pub const ROSEPINE: Palette = themed(
    true, 0x191724, 0x1f1d2e, 0x26233a, 0x2a273f, 0xe0def4, 0xaaa8bc, 0x9290a3, 0x757384, 0x2a273f,
    0xebbcba, 0x4a3540, 0x26233a, 0xeb6f92, 0xf6c177, 0x9ccfd8,
);

/// GitHub Dark: an independent adaptation of the palette's published colours.
pub const GITHUBDARK: Palette = themed(
    true, 0x0d1117, 0x010409, 0x161b22, 0x21262d, 0xe6edf3, 0xa1a7ad, 0x898e94, 0x6c7278, 0x30363d,
    0x448ef8, 0x1f3b63, 0x161b22, 0xf8544d, 0xd29922, 0x58a6ff,
);

/// GitHub Light: an independent adaptation of the palette's published colours.
pub const GITHUBLIGHT: Palette = themed(
    false, 0xffffff, 0xf6f8fa, 0xf6f8fa, 0xffffff, 0x1f2328, 0x5b5e62, 0x6d7073, 0x8b8d8f,
    0xd0d7de, 0x0969da, 0xddf4ff, 0xf6f8fa, 0xcf222e, 0x976500, 0x0969da,
);

/// Monokai: an independent adaptation of the palette's published colours.
pub const MONOKAI: Palette = themed(
    true, 0x272822, 0x1e1f1c, 0x3e3d32, 0x49483e, 0xf8f8f2, 0xd2d3cd, 0xb7b8b2, 0x969690, 0x3e3d32,
    0xa6e22e, 0x3f4a1e, 0x3e3d32, 0xfc9bbe, 0xe6db74, 0x66d9ef,
);

/// Solarized Dark: an independent adaptation of the palette's published colours.
pub const SOLARIZEDDARK: Palette = themed(
    true, 0x002b36, 0x00252e, 0x073642, 0x0d4351, 0xeee8d5, 0xc1c4b7, 0xa2aca2, 0x7c8d89, 0x0d4351,
    0x5db8b1, 0x0f4d4d, 0x073642, 0xec908f, 0xc8a842, 0x70b2e1,
);

/// Solarized Light: an independent adaptation of the palette's published colours.
pub const SOLARIZEDLIGHT: Palette = themed(
    false, 0xfdf6e3, 0xeee8d5, 0xeee8d5, 0xfffbf0, 0x073642, 0x365a61, 0x4c6c6f, 0x6e8786,
    0xe0dac6, 0x19736c, 0xd5ede6, 0xfffbf0, 0xc0261f, 0x7a5d00, 0x1e6ba7,
);

/// Midnight Blue: an independent adaptation of the palette's published colours.
pub const MIDNIGHTBLUE: Palette = themed(
    true, 0x0b1426, 0x08101f, 0x13213b, 0x1a2b4a, 0xe8eefc, 0xa3aaba, 0x8d95a4, 0x6e7686, 0x1a2b4a,
    0x5392ff, 0x1d3a6e, 0x13213b, 0xff6b81, 0xffc857, 0x5ad1ff,
);

/// Discord-inspired: an independent adaptation of the palette's published colours.
pub const DISCORDDARK: Palette = themed(
    true, 0x313338, 0x2b2d31, 0x383a40, 0x404249, 0xf2f3f5, 0xc8c9cb, 0xaeb0b3, 0x8e8f93, 0x3f4147,
    0xa5acf8, 0x3c4270, 0x383a40, 0xf89799, 0xf0b232, 0x38bbfd,
);

/// Blue slate with sea-glass accents. Leave headroom for reflected light
/// under secondary text and for the warmer colours of Sunset and Ember.
pub const MIRROR_GLASS: Palette = Palette {
    muted_foreground: rgb(0xcfe0ef),
    subtle_foreground: rgb(0xb3c8df),
    faint_foreground: rgb(0x9bb2c9),
    danger: rgb(0xffb2b9),
    ring: rgb(0x9dcaff),
    list_active: rgb(0x214559),
    ..themed(
        true, 0x0b141f, 0x111d2b, 0x1c2b3c, 0x26374b, 0xf2f8ff, 0xc3d4e6, 0xa1b8ce, 0x8197ae,
        0x34495e, 0x67e1cf, 0x124952, 0x223447, 0xff96a1, 0xffd48a, 0x91ceff,
    )
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::material::Glass;
    use crate::theme::wallpaper::Wallpaper;

    /// The contrast a pair of colours has, per WCAG 2.1.
    fn contrast(a: Rgb, b: Rgb) -> f32 {
        let (x, y) = (a.luminance(), b.luminance());
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// `on` picks the ink that actually reads, in every preset and on every
    /// surface it is asked about. A threshold on the surface alone put the
    /// light preset's dark navy on its mid-tone green at about 1.8:1.
    /// WCAG AA for body text. The same number the sweep below uses, named
    /// once so the two cannot drift.
    const AA_TEXT: f32 = 4.5;

    #[test]
    fn the_chosen_ink_is_always_the_higher_contrast_one() {
        for preset in Preset::ALL {
            let p = preset.palette();
            for (surface_name, surface) in [
                ("primary", p.primary),
                ("background", p.background),
                ("elevated", p.elevated),
                ("secondary", p.secondary),
                ("danger", p.danger),
                ("warning", p.warning),
                ("success", p.success),
            ] {
                let chosen = p.on(surface);
                let other = if chosen == p.background {
                    p.foreground
                } else {
                    p.background
                };
                assert!(
                    contrast(chosen, surface) >= contrast(other, surface),
                    "{}: on {surface_name} it picked the worse ink ({:.2}:1 over {:.2}:1)",
                    preset.id(),
                    contrast(chosen, surface),
                    contrast(other, surface),
                );
                // The better of two is not the same as readable. A preset
                // whose inks both fail on an accent would pass the comparison
                // above and still be text nobody can read — which is the
                // defect `on` was written for, so it is the one to assert.
                assert!(
                    contrast(chosen, surface) >= AA_TEXT,
                    "{}: the best ink on {surface_name} is only {:.2}:1",
                    preset.id(),
                    contrast(chosen, surface),
                );
            }
        }
    }

    /// Every ink, on every surface it can land on, in every preset.
    ///
    /// A contrast pass done once is a contrast pass that lasts until the next
    /// colour is nudged, so it is a test instead. The thresholds encode what
    /// each token is *for*:
    ///
    /// - `foreground` and `muted_foreground` carry prose, and are held well
    ///   above AA so there is room for a hierarchy underneath them.
    /// - `subtle_foreground` is metadata — timestamps, counters — which is
    ///   still text a person reads, so it meets AA exactly.
    /// - `faint_foreground` is chrome and disabled glyphs, which WCAG exempts;
    ///   3:1 is the non-text threshold, and it is what keeps the token from
    ///   sliding into the background entirely.
    #[test]
    fn every_ink_is_legible_on_every_surface() {
        const AA: f32 = AA_TEXT;
        for preset in Preset::ALL {
            let p = preset.palette();
            let surfaces = [p.background, p.sidebar, p.secondary, p.elevated];
            let inks = [
                ("foreground", p.foreground, 7.0),
                ("muted_foreground", p.muted_foreground, 6.0),
                ("subtle_foreground", p.subtle_foreground, AA),
                ("faint_foreground", p.faint_foreground, 3.0),
                ("primary", p.primary, AA),
                ("danger", p.danger, AA),
                ("warning", p.warning, AA),
                ("success", p.success, AA),
                ("info", p.info, AA),
            ];
            for (name, ink, floor) in inks {
                for surface in surfaces {
                    let ratio = contrast(ink, surface);
                    assert!(
                        ratio >= floor,
                        "{}: {name} on {surface} is {ratio:.2}:1, below {floor}:1",
                        preset.id(),
                    );
                }
            }
        }
    }

    #[test]
    fn every_link_is_legible_on_its_bubble() {
        for preset in Preset::ALL {
            let p = preset.palette();
            let glass = Glass::resolve(preset, p, Wallpaper::Classic)
                .map(|g| [g.sent_ground, g.received_ground]);
            for ground in [p.message_sent, p.message_received]
                .into_iter()
                .chain(glass.into_iter().flatten())
            {
                let ink = p.bubble_link(ground);
                let ratio = contrast(ink, ground);
                assert!(
                    ratio >= LINK_CONTRAST_FLOOR,
                    "{}: link {ink} on {ground} is {ratio:.2}:1, below {LINK_CONTRAST_FLOOR}:1",
                    preset.id(),
                );
            }
        }
    }

    /// The read tick is the only thing separating "seen" from "delivered" on
    /// a double tick, so every preset must clear the same two floors on every
    /// surface a tick is drawn on: AA contrast against that surface, and a
    /// clear colour gap from the delivered ink it replaces.
    #[test]
    fn every_read_tick_is_legible_and_apart_from_delivered() {
        for preset in Preset::ALL {
            let p = preset.palette();
            let delivered = p.bubble_tick();
            let delivered_contrast = delivered.contrast(p.message_sent);
            assert!(
                delivered_contrast >= DELIVERED_TICK_CONTRAST,
                "{}: delivered tick {delivered} on sent bubble is {delivered_contrast:.2}:1, below {DELIVERED_TICK_CONTRAST}:1",
                preset.id(),
            );
            let grounds = [
                ("sent bubble", p.message_sent, delivered),
                ("background", p.background, p.subtle_foreground),
                ("sidebar", p.sidebar, p.subtle_foreground),
                ("secondary", p.secondary, p.subtle_foreground),
                ("elevated", p.elevated, p.subtle_foreground),
                ("selected row", p.list_active, p.subtle_foreground),
            ];
            for (surface, ground, delivered) in grounds {
                let tick = p.read_tick(ground, delivered);
                let contrast = tick.contrast(ground);
                assert!(
                    contrast >= READ_TICK_CONTRAST,
                    "{}: read tick {tick} on {surface} is {contrast:.2}:1, below {READ_TICK_CONTRAST}:1",
                    preset.id(),
                );
                let separation = tick.distance(delivered);
                assert!(
                    separation >= READ_TICK_SEPARATION,
                    "{}: read tick {tick} on {surface} is only {separation:.1} from delivered {delivered}",
                    preset.id(),
                );
            }

            // The glass presets do not paint the solid bubble colour: their
            // bubbles are translucent gradients. The ticks must clear the
            // same floors on the composite the glass resolves to.
            if let Some(glass) = Glass::resolve(preset, p, Wallpaper::Classic) {
                let delivered = p.muted_foreground;
                let ground = glass.sent_ground;
                let delivered_contrast = delivered.contrast(ground);
                assert!(
                    delivered_contrast >= DELIVERED_TICK_CONTRAST,
                    "{}: glass delivered tick {delivered} on {ground} is {delivered_contrast:.2}:1, below {DELIVERED_TICK_CONTRAST}:1",
                    preset.id(),
                );
                let tick = p.read_tick(ground, delivered);
                let contrast = tick.contrast(ground);
                assert!(
                    contrast >= READ_TICK_CONTRAST,
                    "{}: glass read tick {tick} on {ground} is {contrast:.2}:1, below {READ_TICK_CONTRAST}:1",
                    preset.id(),
                );
                let separation = tick.distance(delivered);
                assert!(
                    separation >= READ_TICK_SEPARATION,
                    "{}: glass read tick {tick} on {ground} is only {separation:.1} from delivered {delivered}",
                    preset.id(),
                );
            }
        }
    }

    /// Whoever is quoted, on either bubble. The glass presets are measured on
    /// what their see-through bubbles come to.
    #[test]
    fn a_quote_is_legible_on_its_tile_in_every_preset() {
        for preset in Preset::ALL {
            let p = preset.palette();
            let mut grounds = vec![("sent", p.message_sent), ("received", p.message_received)];
            if let Some(glass) = Glass::resolve(preset, p, Wallpaper::Classic) {
                grounds.push(("glass sent", glass.ground(true)));
                grounds.push(("glass received", glass.ground(false)));
            }
            for (bubble, ground) in grounds {
                for speaker in p.speakers {
                    let tile = p.quote_tile(ground, speaker);
                    let rest = ground.mix(tile.wash, tile.rest);
                    for (what, ink) in [("name", tile.name), ("words", tile.words)] {
                        let ratio = contrast(ink, rest);
                        assert!(
                            ratio >= AA_TEXT,
                            "{}: {what} {ink} on the {bubble} tile is {ratio:.2}:1",
                            preset.id(),
                        );
                    }
                    if !bubble.starts_with("glass") {
                        let hovered = ground.mix(tile.wash, tile.hover);
                        for ink in [tile.name, tile.words_hover] {
                            assert!(contrast(ink, hovered) >= AA_TEXT, "{}", preset.id());
                        }
                    }
                }
            }
        }
    }

    /// A colour that reads already is the one the person has elsewhere.
    #[test]
    fn a_quoted_name_changes_only_as_far_as_it_must() {
        let p = Preset::ClassicDark.palette();
        let legible = p.foreground;
        assert_eq!(p.quote_tile(p.message_received, legible).name, legible);
        let hidden = p.message_received;
        assert_ne!(p.quote_tile(p.message_received, hidden).name, hidden);
    }

    /// The four inks have to stay four: a legibility fix that flattens them
    /// into one another buys contrast by losing the hierarchy it was for.
    #[test]
    fn the_ink_hierarchy_stays_a_hierarchy() {
        for preset in Preset::ALL {
            let p = preset.palette();
            let steps = [
                p.foreground,
                p.muted_foreground,
                p.subtle_foreground,
                p.faint_foreground,
            ];
            for pair in steps.windows(2) {
                let apart = contrast(pair[0], p.background) / contrast(pair[1], p.background);
                assert!(
                    apart >= 1.2,
                    "{}: {} and {} are the same step",
                    preset.id(),
                    pair[0],
                    pair[1],
                );
            }
        }
    }

    #[test]
    fn parses_both_hex_forms() {
        assert_eq!("#7aa2f7".parse::<Rgb>().unwrap(), Rgb(0x7aa2f7));
        assert_eq!("#7af".parse::<Rgb>().unwrap(), Rgb(0x77aaff));
    }

    #[test]
    fn rejects_malformed_colours() {
        // Each of these would otherwise resolve to a plausible-looking black.
        for bad in ["7aa2f7", "#7aa2f", "#gggggg", "", "#"] {
            assert!(bad.parse::<Rgb>().is_err(), "{bad} should not parse");
        }
    }

    #[test]
    fn colour_round_trips_through_its_string_form() {
        let colour = Rgb(0x2b4d4a);
        assert_eq!(colour.to_string().parse::<Rgb>().unwrap(), colour);
    }

    #[test]
    fn mix_reaches_both_endpoints() {
        let a = Rgb(0x000000);
        let b = Rgb(0xffffff);
        assert_eq!(a.mix(b, 0.0), a);
        assert_eq!(a.mix(b, 1.0), b);
        assert_eq!(a.mix(b, 0.5), Rgb(0x808080));
    }

    #[test]
    fn readable_ink_flips_with_surface_luminance() {
        let dark = TOKYO_NIGHT;
        // Teal `primary` is light enough to need the dark ground as ink.
        assert_eq!(dark.on(dark.primary), dark.background);
        assert_eq!(dark.on(dark.background), dark.foreground);
    }

    #[test]
    fn speaker_hue_is_stable_for_an_identity() {
        let palette = TOKYO_NIGHT;
        let jid = "5521999999999@s.whatsapp.net";
        assert_eq!(palette.speaker(jid), palette.speaker(jid));
        for user in 0..20 {
            assert_eq!(
                palette.speaker(&format!("{user}@s.whatsapp.net")),
                palette.speaker(&format!("{user}:7@s.whatsapp.net")),
                "a second device is still the same person"
            );
        }
    }

    #[test]
    fn every_preset_id_round_trips() {
        for preset in Preset::ALL {
            assert_eq!(preset.id().parse::<Preset>().unwrap(), preset);
        }
    }

    #[test]
    fn unknown_preset_is_rejected() {
        assert!("not-a-theme".parse::<Preset>().is_err());
    }
}
