//! Mirror Glass uses GPUI's ordinary two-stop quad fill. The wallpaper is
//! already low-frequency artwork, so a tinted wash can transmit some colour
//! without a backdrop capture, extra render pass or idle animation.
//! Resolve once when the theme changes, including edits to theme.json.

use gpui::{App, Background, Hsla, linear_color_stop, linear_gradient};

use super::{ActiveProductTheme as _, Palette, Preset, Rgb, wallpaper::Wallpaper};

pub struct Glass {
    panel: Background,
    sent: Background,
    received: Background,
    pub edge: Hsla,
}

fn ink(rgb: Rgb) -> Hsla {
    gpui::rgb(rgb.0).into()
}

fn readable(text: Rgb, surface: Rgb) -> bool {
    let (a, b) = (text.luminance(), surface.luminance());
    (a.max(b) + 0.05) >= 4.5 * (a.min(b) + 0.05)
}

impl Glass {
    pub fn resolve(preset: Preset, palette: Palette, wallpaper: Wallpaper) -> Option<Self> {
        // Plain is the opaque alternative, with the same colours and accents.
        if preset != Preset::MirrorGlass || wallpaper == Wallpaper::Plain {
            return None;
        }
        let reflection = wallpaper.reflection(&palette);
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
                        return Background::from(ink(base));
                    }
                }
            }
            linear_gradient(
                157.0,
                linear_color_stop(ink(high).opacity(0.94), 0.0),
                linear_color_stop(ink(low).opacity(0.86), 1.0),
            )
        };
        Some(Self {
            panel: fill(palette.sidebar, 0.33, palette.subtle_foreground),
            sent: fill(palette.message_sent, 0.09, palette.muted_foreground),
            received: fill(palette.message_received, 0.17, palette.subtle_foreground),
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
    fn glass_is_opt_in_and_plain_stays_opaque() {
        for preset in Preset::ALL {
            for wallpaper in Wallpaper::ALL {
                let glass = Glass::resolve(preset, preset.palette(), wallpaper);
                assert_eq!(
                    glass.is_some(),
                    preset == Preset::MirrorGlass && wallpaper != Wallpaper::Plain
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
