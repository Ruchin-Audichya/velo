//! Native blur is applied once per window transition. A dark backing limits
//! light transmitted from the desktop even over white. No screen capture.
//! Other compositors keep the opaque base and in-app wallpaper reflections.

use gpui::{App, Background, Hsla, linear_color_stop, linear_gradient};

use super::{ActiveProductTheme as _, Palette, Preset, Rgb, wallpaper::Wallpaper};

pub struct Glass {
    pub(super) native: bool,
    pub(super) panel: Background,
    pub(super) sent: Background,
    pub(super) received: Background,
    /// The worst-case composite behind the sent bubble: the more transparent
    /// gradient stop over the desktop extreme for this preset's polarity.
    pub(super) sent_ground: Rgb,
    pub edge: Hsla,
}

pub(super) fn ink(rgb: Rgb) -> Hsla {
    gpui::rgb(rgb.0).into()
}

pub(super) fn readable(text: Rgb, surface: Rgb) -> bool {
    let (a, b) = (text.luminance(), surface.luminance());
    (a.max(b) + 0.05) >= 4.5 * (a.min(b) + 0.05)
}

impl Glass {
    pub fn resolve(preset: Preset, palette: Palette, wallpaper: Wallpaper) -> Option<Self> {
        // Plain is the opaque alternative, with the same colours and accents.
        if wallpaper == Wallpaper::Plain {
            return None;
        }
        if preset.is_liquid() {
            return super::liquid_glass::resolve(preset, palette, wallpaper);
        }
        if preset != Preset::MirrorGlass {
            return None;
        }
        let reflection = wallpaper.reflection(&palette);
        let rear = if preset.is_dark() {
            Rgb(0xffffff)
        } else {
            Rgb(0)
        };
        let fill = |base: Rgb, amount: f32, metadata: Rgb| {
            let low = base.mix(reflection, amount);
            let high = low.mix(palette.foreground, 0.045);
            // Keep custom overrides on the solid path if even a restrained
            // highlight would lose contrast. Bound all three channels of
            // the built-in dark wallpapers, including their brightest glow.
            for stop in [high, low] {
                for backdrop in [Rgb(0), Rgb(0x555e68), palette.background] {
                    let surface = stop.mix(backdrop, 0.14);
                    if !readable(palette.foreground, surface) || !readable(metadata, surface) {
                        return (Background::from(ink(base)), base);
                    }
                }
            }
            // The low stop is the more transparent one (0.86) and therefore
            // where the bubble comes closest to the desktop behind it.
            let ground = low.mix(rear, 1.0 - 0.86);
            (
                linear_gradient(
                    157.0,
                    linear_color_stop(ink(high).opacity(0.94), 0.0),
                    linear_color_stop(ink(low).opacity(0.86), 1.0),
                ),
                ground,
            )
        };
        let (panel, _) = fill(palette.sidebar, 0.33, palette.subtle_foreground);
        let (sent, sent_ground) = fill(palette.message_sent, 0.09, palette.muted_foreground);
        let (received, _) = fill(palette.message_received, 0.17, palette.subtle_foreground);
        Some(Self {
            native: false,
            panel,
            sent,
            received,
            sent_ground,
            edge: ink(palette.foreground).opacity(0.15),
        })
    }

    pub fn bubble(&self, outgoing: bool) -> Background {
        if outgoing { self.sent } else { self.received }
    }

    pub fn panel(&self) -> Background {
        self.panel
    }
}

#[cfg(windows)]
mod imp {
    pub(super) const SYSTEM_EFFECTS: bool = true;
    use windows::UI::ViewManagement::{AccessibilitySettings, UISettings};

    pub(super) fn allowed() -> bool {
        AccessibilitySettings::new()
            .and_then(|s| s.HighContrast())
            .is_ok_and(|on| !on)
            && UISettings::new()
                .and_then(|s| s.AdvancedEffectsEnabled())
                .unwrap_or(false)
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) const SYSTEM_EFFECTS: bool = false;
    pub(super) fn allowed() -> bool {
        false
    }
}

// Neutral carbon under the glass lets more colour through than the
// regular navy base at the same maximum luminance.
const BACKING: Rgb = Rgb(0x010306);
const TRANSMISSION: f32 = 0.25;

fn safe_backing(p: Palette) -> bool {
    // Restrict native composition to the audited palette. Custom themes can
    // override any ink independently, including hover and disabled states.
    if p != Preset::MirrorGlass.palette() {
        return false;
    }
    let brightest = BACKING.mix(Rgb(0xffffff), TRANSMISSION);
    [
        p.foreground,
        p.muted_foreground,
        p.subtle_foreground,
        p.faint_foreground,
        p.primary,
        p.danger,
    ]
    .into_iter()
    .all(|ink| readable(ink, brightest))
}

pub fn appearance(cx: &App) -> gpui::WindowBackgroundAppearance {
    let theme = cx.product();
    appearance_for(theme.preset, theme.wallpaper, native_enabled(cx))
}

fn appearance_for(
    preset: Preset,
    wallpaper: Wallpaper,
    native: bool,
) -> gpui::WindowBackgroundAppearance {
    if native && preset.is_clear() && wallpaper == Wallpaper::Classic {
        gpui::WindowBackgroundAppearance::Transparent
    } else if native {
        gpui::WindowBackgroundAppearance::Blurred
    } else {
        gpui::WindowBackgroundAppearance::Opaque
    }
}

pub fn native_enabled(cx: &App) -> bool {
    cx.product().glass.as_ref().is_some_and(|g| g.native)
}

pub fn refresh_backdrop(cx: &mut App) {
    let product = cx.global_mut::<super::ProductTheme>();
    // Recheck on focus so switching high contrast on and off restores
    // both the desktop and the in-app material without changing preferences.
    if product.preset.is_clear() && imp::SYSTEM_EFFECTS {
        let native = imp::allowed();
        if !native {
            let ticks = super::Ticks::resolve(product.palette, None);
            product.glass = None;
            product.ticks = ticks;
        } else if product.glass.is_none() {
            let glass = Glass::resolve(product.preset, product.palette, product.wallpaper);
            let ticks = super::Ticks::resolve(product.palette, glass.as_ref());
            product.glass = glass;
            product.ticks = ticks;
        }
        let fill = if let Some(glass) = product.glass.as_mut() {
            glass.native = true;
            super::liquid_glass::backing(product.preset, true)
        } else {
            ink(product.palette.background)
        };
        cx.global_mut::<gpui_component::theme::Theme>()
            .tokens
            .background
            .background = fill.into();
        return;
    }
    let Some(glass) = product.glass.as_mut() else {
        return;
    };
    let p = product.palette;
    if product.preset.is_liquid() {
        glass.native = imp::allowed();
        let fill = super::liquid_glass::backing(product.preset, glass.native);
        cx.global_mut::<gpui_component::theme::Theme>()
            .tokens
            .background
            .background = fill.into();
        return;
    }
    glass.native = safe_backing(p) && imp::allowed();
    let native = glass.native;
    if native {
        let reflection = product.wallpaper.reflection(&p);
        glass.panel = linear_gradient(
            152.,
            linear_color_stop(ink(reflection).opacity(0.16), 0.),
            linear_color_stop(ink(p.sidebar).opacity(0.05), 1.),
        );
    } else {
        let glass = Glass::resolve(product.preset, p, product.wallpaper);
        let ticks = super::Ticks::resolve(p, glass.as_ref());
        product.glass = glass;
        product.ticks = ticks;
    }
    // Only the window backing changes. Menus, controls and dialogs retain
    // the ordinary opaque background token colour.
    let theme = cx.global_mut::<gpui_component::theme::Theme>();
    theme.tokens.background.background = if native {
        ink(BACKING).opacity(1. - TRANSMISSION)
    } else {
        ink(p.background)
    }
    .into();
}

pub fn panel(cx: &App, fallback: Hsla) -> Background {
    cx.product()
        .glass
        .as_ref()
        .map_or_else(|| fallback.into(), Glass::panel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_clear_classic_requests_unfiltered_desktop_glass() {
        use gpui::WindowBackgroundAppearance as A;
        for preset in [Preset::ClearDark, Preset::ClearLight] {
            assert_eq!(
                appearance_for(preset, Wallpaper::Classic, true),
                A::Transparent
            );
            assert_eq!(appearance_for(preset, Wallpaper::Classic, false), A::Opaque);
            assert_eq!(
                appearance_for(preset, Wallpaper::BlueTide, true),
                A::Blurred
            );
        }
        assert_eq!(
            appearance_for(Preset::LiquidGlassDark, Wallpaper::Classic, true),
            A::Blurred
        );
    }

    #[test]
    fn native_backing_keeps_text_readable_over_white() {
        let mut palette = Preset::MirrorGlass.palette();
        assert!(safe_backing(palette));
        palette.subtle_foreground = palette.background;
        assert!(!safe_backing(palette));
    }

    #[test]
    fn glass_is_opt_in_and_plain_stays_opaque() {
        for preset in Preset::ALL {
            for wallpaper in Wallpaper::ALL {
                let glass = Glass::resolve(preset, preset.palette(), wallpaper);
                assert_eq!(
                    glass.is_some(),
                    (preset == Preset::MirrorGlass || preset.is_liquid())
                        && wallpaper != Wallpaper::Plain
                );
            }
        }
    }

    #[test]
    fn panels_follow_the_wallpaper_and_unsafe_highlights_fall_back() {
        let preset = Preset::MirrorGlass;
        let mut p = preset.palette();
        let ember = Glass::resolve(preset, p, Wallpaper::Ember).unwrap();
        let ocean = Glass::resolve(preset, p, Wallpaper::Ocean).unwrap();
        assert_ne!(ember.panel(), ocean.panel());
        assert_ne!(ocean.bubble(true), Background::from(ink(p.message_sent)));
        assert_ne!(
            ocean.bubble(false),
            Background::from(ink(p.message_received))
        );
        p.subtle_foreground = p.message_received;
        let custom = Glass::resolve(preset, p, Wallpaper::Ocean).unwrap();
        assert_eq!(
            custom.bubble(false),
            Background::from(ink(p.message_received))
        );
        assert_eq!(custom.bubble(true), ocean.bubble(true));
    }
}
