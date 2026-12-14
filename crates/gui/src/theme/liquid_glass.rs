//! Liquid Glass is resolved at theme installation. GPUI shades the window
//! backdrop once and paints the bevels with its existing rounded-quad pipeline.
//! There is no per-frame readback, texture allocation or animation timer.
use super::{
    ActiveProductTheme as _, Palette, Preset, Rgb,
    material::{Glass, ink},
    wallpaper::Wallpaper,
};
use gpui::{App, Background, BoxShadow, Hsla, Styled, linear_color_stop, linear_gradient};

const WHITE: Rgb = Rgb(0xffffff);
const BLACK: Rgb = Rgb(0x010306);

pub fn eligible(preset: Preset, p: Palette, wallpaper: Wallpaper) -> bool {
    preset.is_liquid() && wallpaper != Wallpaper::Plain && p == preset.palette()
}

pub fn active(cx: &App) -> bool {
    cx.product().preset.is_liquid() && cx.product().glass.is_some()
}

pub(super) fn backing(preset: Preset, native: bool) -> Hsla {
    if !native {
        return ink(preset.palette().background);
    }
    if preset.is_dark() {
        ink(BLACK).opacity(0.75)
    } else {
        ink(WHITE).opacity(0.84)
    }
}

fn wash(a: Rgb, b: Rgb, high: f32, low: f32) -> Background {
    linear_gradient(
        149.,
        linear_color_stop(ink(a).opacity(high), 0.),
        linear_color_stop(ink(b).opacity(low), 1.),
    )
}

pub(super) fn resolve(preset: Preset, p: Palette, wallpaper: Wallpaper) -> Option<Glass> {
    if !eligible(preset, p, wallpaper) {
        return None;
    }
    let tint = p.sidebar.mix(wallpaper.reflection(&p), 0.14);
    let panel = if wallpaper.image().is_some() {
        // A diffuse reflection of the artwork, without decoding another image
        // or copying the pixels under the navigation and search controls.
        wash(p.sidebar.mix(p.ring, 0.13), tint, 0.62, 0.55)
    } else {
        wash(tint, p.sidebar, 0.24, 0.09)
    };
    let bubble = |base: Rgb| wash(base.mix(WHITE, 0.04), base, 0.96, 0.91);
    Some(Glass {
        native: false,
        panel,
        sent: bubble(p.message_sent),
        received: bubble(p.message_received),
        edge: ink(if preset.is_dark() {
            WHITE
        } else {
            p.foreground
        })
        .opacity(0.10),
    })
}

#[derive(Clone, Copy)]
pub enum Surface {
    Chrome,
    Bubble,
    Composer,
    Popover,
    Date,
    Menu,
}

/// Reuse the theme's resolved tint on full-height panes. Compact cards
/// keep a denser reading surface, with a single inset highlight and no blur.
pub trait LiquidSurface: Styled + Sized {
    fn glass_pane(self, fallback: Hsla, cx: &App) -> Self {
        if !active(cx) {
            return self.bg(fallback);
        }
        glass_panel(
            self.bg(super::material::panel(cx, fallback)),
            Surface::Chrome,
            cx,
        )
    }

    fn glass_card(self, fallback: Hsla, cx: &App) -> Self {
        if !active(cx) {
            return self.bg(fallback);
        }
        let p = cx.product().palette;
        let base = wash(p.elevated.mix(WHITE, 0.035), p.sidebar, 0.96, 0.91);
        glass_panel(self.bg(base), Surface::Bubble, cx)
    }
}
impl<T: Styled> LiquidSurface for T {}

/// Inset shadows follow asymmetric corners without inserting another hit target.
/// Keep wide shadows off scrolling bubble rows.
pub fn glass_panel<T: Styled>(el: T, kind: Surface, cx: &App) -> T {
    if !active(cx) {
        return el;
    }
    let product = cx.product();
    let m = product.metrics;
    let p = product.palette;
    let line = m.hairline();
    let rim = |alpha| BoxShadow::new(line, line, ink(WHITE).opacity(alpha)).inset();
    let edge = ink(if product.preset.is_dark() {
        WHITE
    } else {
        p.foreground
    })
    .opacity(0.08);
    match kind {
        Surface::Bubble => el.shadow(vec![rim(0.18)]),
        Surface::Chrome => el.border_color(edge).shadow(vec![rim(0.35)]),
        Surface::Menu => el.rounded(m.radius_md()).shadow(vec![rim(0.42)]),
        Surface::Composer | Surface::Popover | Surface::Date => {
            let ambient = BoxShadow::new(
                gpui::Pixels::default(),
                m.space_sm(),
                ink(p.scrim).opacity(if product.preset.is_dark() { 0.26 } else { 0.12 }),
            )
            .blur_radius(m.space_md());
            el.bg(wash(p.elevated.mix(WHITE, 0.035), p.sidebar, 0.96, 0.91))
                .border_1()
                .border_color(edge)
                .shadow(vec![ambient, rim(0.42)])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::material::readable;
    use super::*;

    #[test]
    fn liquid_inks_survive_extreme_backdrops_and_presets_round_trip() {
        for mode in [Preset::LiquidGlassDark, Preset::LiquidGlassLight] {
            assert_eq!(mode.id().parse::<Preset>().unwrap(), mode);
            let mut p = mode.palette();
            for rear in [WHITE, Rgb(0)] {
                let base = backing(mode, true);
                let backing = if mode.is_dark() { BLACK } else { WHITE }.mix(rear, 1. - base.a);
                for color in [
                    p.foreground,
                    p.muted_foreground,
                    p.subtle_foreground,
                    p.primary,
                    p.danger,
                ] {
                    assert!(readable(color, backing), "{mode:?} {color} on {backing}");
                }
                for surface in [p.elevated, p.sidebar, p.message_received, p.message_sent] {
                    for stop in [surface, surface.mix(WHITE, 0.04)] {
                        for color in [p.foreground, p.muted_foreground, p.subtle_foreground] {
                            assert!(
                                readable(color, stop.mix(rear, 0.09)),
                                "{mode:?} {color} on {stop} over {rear}"
                            );
                        }
                    }
                }
            }
            p.foreground = p.background;
            assert!(resolve(mode, p, Wallpaper::Classic).is_none());
        }
    }
}
