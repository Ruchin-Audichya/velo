//! Liquid Glass is resolved at theme installation. GPUI shades the window
//! backdrop once and paints the bevels with its existing rounded-quad pipeline.
//! There is no per-frame readback, texture allocation or animation timer.
use super::{
    ActiveProductTheme as _, Palette, Preset, Rgb,
    material::{Area, Glass, ink},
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
    if preset.is_clear() {
        return ink(preset.palette().background).opacity(if preset.is_dark() {
            0.84
        } else {
            0.90
        });
    }
    if preset.is_dark() {
        ink(BLACK).opacity(0.75)
    } else {
        ink(WHITE).opacity(0.84)
    }
}

#[cfg(all(windows, feature = "prism"))]
mod imp {
    pub(super) fn optical(base: gpui::Background) -> gpui::Background {
        prism_windows::prism::register(base)
    }
}

#[cfg(not(all(windows, feature = "prism")))]
mod imp {
    pub(super) fn optical(base: gpui::Background) -> gpui::Background {
        base
    }
}

fn wash(a: Rgb, b: Rgb, high: f32, low: f32) -> Background {
    linear_gradient(
        149.,
        linear_color_stop(ink(a).opacity(high), 0.),
        linear_color_stop(ink(b).opacity(low), 1.),
    )
}

/// Keep even the open timeline quiet. Bound panel transmission at both
/// ends of each gradient against the worst possible desktop for these
/// inks. Done once per palette/wallpaper change, never per message.
fn clear_stop(base: Rgb, rear: Rgb, inks: &[Rgb]) -> f32 {
    let mut low = 0.;
    let mut high = 0.15;
    for _ in 0..8 {
        let transmission = (low + high) * 0.5;
        let surface = base.mix(rear, transmission);
        if inks
            .iter()
            .all(|&text| super::material::readable(text, surface))
        {
            low = transmission;
        } else {
            high = transmission;
        }
    }
    (1.0_f32 - low + 0.025).min(1.)
}

pub fn clear(cx: &App) -> bool {
    cx.product().preset.is_clear() && cx.product().glass.is_some()
}

fn clear_material(preset: Preset, p: Palette, wallpaper: Wallpaper) -> Glass {
    let rear = if preset.is_dark() { WHITE } else { Rgb(0) };
    let tint = wallpaper.reflection(&p);
    let pane = |base: Rgb, inks: &[Rgb]| -> (Background, Rgb) {
        let a = base.mix(tint, 0.06).mix(WHITE, 0.025);
        let b = base.mix(p.background, 0.25);
        let high = (clear_stop(a, rear, inks) + 0.045).min(1.);
        let low = clear_stop(b, rear, inks);
        // The more transparent stop is where the glass comes closest to the
        // desktop behind it, so it is the tick's worst-case ground.
        let (stop, alpha) = if high <= low { (a, high) } else { (b, low) };
        let ground = stop.mix(rear, 1.0 - alpha);
        (wash(a, b, high, low), ground)
    };
    let text = [p.foreground, p.muted_foreground, p.subtle_foreground];
    let (panel, _) = pane(
        p.sidebar,
        &[
            p.foreground,
            p.muted_foreground,
            p.subtle_foreground,
            p.primary,
            p.danger,
        ],
    );
    let (sent, sent_ground) = pane(p.message_sent, &text);
    let (received, _) = pane(p.message_received, &text);
    Glass {
        native: false,
        panel,
        sent,
        received,
        sent_ground,
        edge: ink(p.foreground).opacity(0.23),
    }
}

fn frosted_stops(preset: Preset, p: Palette, wallpaper: Wallpaper) -> [(Rgb, f32); 2] {
    let rear = if preset.is_dark() { WHITE } else { Rgb(0) };
    let inks = [
        p.foreground,
        p.muted_foreground,
        p.subtle_foreground,
        p.primary,
        p.danger,
    ];
    let tint = wallpaper.reflection(&p);
    [p.sidebar.mix(tint, 0.045), p.sidebar.mix(p.background, 0.2)].map(|base| {
        let opacity = clear_stop(base, rear, &inks).max(0.92);
        (base, opacity)
    })
}

fn frosted_panel(preset: Preset, p: Palette, wallpaper: Wallpaper) -> Background {
    let [(a, top), (b, bottom)] = frosted_stops(preset, p, wallpaper);
    wash(a, b, top, bottom)
}

pub(super) fn resolve(preset: Preset, p: Palette, wallpaper: Wallpaper) -> Option<Glass> {
    if !eligible(preset, p, wallpaper) {
        return None;
    }
    if preset.is_clear() {
        return Some(clear_material(preset, p, wallpaper));
    }
    // Frosted panels now sit over real artwork all the way to the
    // window edges. Bound their transmission against the brightest or
    // darkest possible crop, independent of the wallpaper's average tint.
    let panel = frosted_panel(preset, p, wallpaper);
    let bubble = |base: Rgb| {
        let top = base.mix(WHITE, 0.04);
        // The lower stop (0.91) is the more transparent one, so over the
        // desktop's extreme for this preset's polarity it is the tick's
        // worst-case ground.
        let rear = if preset.is_dark() { WHITE } else { Rgb(0) };
        (wash(top, base, 0.96, 0.91), base.mix(rear, 1.0 - 0.91))
    };
    let (sent, sent_ground) = bubble(p.message_sent);
    let (received, _) = bubble(p.message_received);
    Some(Glass {
        native: false,
        panel,
        sent,
        received,
        sent_ground,
        edge: ink(if preset.is_dark() {
            WHITE
        } else {
            p.foreground
        })
        .opacity(0.19),
    })
}

#[derive(Clone, Copy)]
pub enum Surface {
    Chrome,
    Bubble,
    Composer,
    Popover,
    Date,
}

/// Reuse the theme's resolved tint on full-height panes. Compact cards
/// keep a denser reading surface, with a single inset highlight and no blur.
pub trait LiquidSurface: Styled + Sized {
    fn glass_pane(self, fallback: Hsla, cx: &App) -> Self {
        self.glass_pane_in(Area::Lists, fallback, cx)
    }

    /// A pane that is the thing being read rather than something beside it.
    fn glass_page(self, fallback: Hsla, cx: &App) -> Self {
        self.glass_pane_in(Area::Page, fallback, cx)
    }

    fn glass_pane_in(self, area: Area, fallback: Hsla, cx: &App) -> Self {
        if !active(cx) {
            return self.bg(super::material::ground(area, cx, fallback));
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

/// Floating composer controls have a stronger directional rim than the pane.
/// The opaque accent remains behind the send icon to protect its contrast.
pub fn command<T: Styled>(el: T, primary: bool, cx: &App) -> T {
    if !active(cx) {
        return el;
    }
    let p = cx.product().palette;
    let line = cx.product().metrics.hairline();
    let fill = if primary {
        wash(p.primary.mix(WHITE, 0.07), p.primary, 1., 1.)
    } else {
        wash(p.elevated.mix(p.primary, 0.18), p.sidebar, 0.95, 0.86)
    };
    el.bg(imp::optical(fill))
        .border_1()
        .border_color(ink(p.primary).opacity(0.48))
        .shadow(vec![
            BoxShadow::new(line, line, ink(WHITE).opacity(0.54)).inset(),
            BoxShadow::new(-line, -line, ink(p.ring).opacity(0.22)).inset(),
        ])
}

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
    .opacity(if product.preset.is_dark() { 0.24 } else { 0.18 });
    // Opposing highlights borrow Glisse's rim lighting model. GPUI paints
    // both as inset rounded quads so asymmetric bubble corners remain intact.
    if product.preset.is_clear() {
        let reflected = |alpha| BoxShadow::new(-line, -line, ink(WHITE).opacity(alpha)).inset();
        let shine = if product.preset.is_dark() { 0.38 } else { 0.80 };
        return match kind {
            Surface::Bubble => el.shadow(vec![rim(shine * 0.7), reflected(shine * 0.35)]),
            Surface::Chrome => el
                .border_color(edge)
                .shadow(vec![rim(shine), reflected(shine * 0.45)]),
            Surface::Composer | Surface::Popover | Surface::Date => {
                let ambient = BoxShadow::new(
                    gpui::Pixels::default(),
                    m.space_sm(),
                    ink(BLACK).opacity(0.19),
                )
                .blur_radius(m.space_lg());
                let light = BoxShadow::new(line, line, ink(WHITE).opacity(0.06))
                    .blur_radius(m.space_sm())
                    .inset();
                let (top, bottom) = match kind {
                    Surface::Composer => (0.94, 0.85),
                    Surface::Date => (0.92, 0.85),
                    _ => (0.98, 0.96),
                };
                let fill = if matches!(kind, Surface::Popover) {
                    wash(
                        p.elevated.mix(p.ring, 0.09),
                        p.sidebar.mix(p.primary, 0.06),
                        1.,
                        0.99,
                    )
                } else {
                    wash(p.elevated, p.sidebar, top, bottom)
                };
                el.bg(if matches!(kind, Surface::Composer | Surface::Popover) {
                    imp::optical(fill)
                } else {
                    fill
                })
                .border_1()
                .border_color(edge)
                .shadow(vec![ambient, light, rim(shine), reflected(shine * 0.65)])
            }
        };
    }
    match kind {
        Surface::Bubble => el.shadow(vec![
            rim(0.27),
            BoxShadow::new(-line, -line, ink(p.ring).opacity(0.16)).inset(),
        ]),
        Surface::Chrome => el.border_color(edge).shadow(vec![rim(0.35)]),
        Surface::Composer | Surface::Popover | Surface::Date => {
            let ambient = BoxShadow::new(
                gpui::Pixels::default(),
                m.space_sm(),
                ink(p.scrim).opacity(if product.preset.is_dark() { 0.26 } else { 0.12 }),
            )
            .blur_radius(m.space_md());
            let fill = wash(p.elevated.mix(WHITE, 0.035), p.sidebar, 0.96, 0.91);
            el.bg(if matches!(kind, Surface::Date) {
                fill
            } else {
                imp::optical(fill)
            })
            .border_1()
            .border_color(edge)
            .shadow(vec![ambient, rim(0.42)])
        }
    }
}

// Adapted from Glisse's rimMap (MIT, Kelvin Zhang, see packaging/release/LICENSE.txt).
// The straight edges already have a continuous inset line. Add only the
// diagonal excess at the two corners facing the light, fading at each seam.
fn glint(x: f32, y: f32) -> u8 {
    let distance = x.hypot(y);
    let depth = 23.1 - distance;
    if !(-0.125..1.6).contains(&depth) {
        return 0;
    }
    let facing = (x + y) / distance;
    let along = depth.max(0.) / (1.22 * facing.max(1.).sqrt());
    let coverage = ((depth + 0.125) * 4.).clamp(0., 1.);
    let diagonal = ((facing - 1.) / (std::f32::consts::SQRT_2 - 1.)).clamp(0., 1.);
    (255. * diagonal * (1. - along.powf(1.5)).max(0.) * coverage).round() as u8
}

/// Two immutable alpha masks shared by every composer, independent of its
/// width, text and attachment count. Only the GPUI quad scales with the rem.
///
/// `lit` says which of the top left and the bottom right corner have the full
/// round the masks are cut for.
pub fn composer_glints(el: gpui::Div, lit: [bool; 2], cx: &App) -> gpui::Div {
    use gpui::ParentElement as _;
    use std::sync::{Arc, OnceLock};
    if !clear(cx) {
        return el;
    }
    static MASKS: OnceLock<[Arc<gpui::RenderImage>; 2]> = OnceLock::new();
    let masks = MASKS.get_or_init(|| {
        [false, true].map(|reverse| {
            let coordinate = |i: u32| {
                let t = (i as f32 + 0.5) / 92.;
                23.1 * if reverse { t } else { 1. - t }
            };
            let pixels = image::RgbaImage::from_fn(92, 92, |x, y| {
                image::Rgba([255, 255, 255, glint(coordinate(x), coordinate(y))])
            });
            Arc::new(gpui::RenderImage::new(smallvec::smallvec![
                image::Frame::new(pixels)
            ]))
        })
    });
    let radius = cx.product().metrics.composer_radius();
    el.relative().children(
        masks
            .iter()
            .enumerate()
            .filter(|(i, _)| lit[*i])
            .map(|(i, mask)| {
                let corner = gpui::img(mask.clone()).absolute().size(radius);
                if i == 0 {
                    corner.top_0().left_0().opacity(0.52)
                } else {
                    corner.bottom_0().right_0().opacity(0.36)
                }
            }),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn glints_fade_before_joining_straight_edges() {
        assert_eq!(super::glint(0., 23.), 0);
        assert_eq!(super::glint(23., 0.), 0);
        assert_eq!(super::glint(0., 0.), 0);
        assert_eq!(super::glint(23., 23.), 0);
        assert!(super::glint(16., 16.) > 150);
    }

    use super::super::material::readable;
    use super::*;

    #[test]
    fn clear_desktop_is_shielded_and_caption_contrast_is_bounded() {
        for preset in [Preset::ClearDark, Preset::ClearLight] {
            assert_eq!(preset.id().parse::<Preset>().unwrap(), preset);
            assert!((0.84..1.).contains(&backing(preset, true).a));
            assert_eq!(backing(preset, false).a, 1.);
            let p = preset.palette();
            let inks = [p.foreground, p.muted_foreground, p.subtle_foreground];
            let worst = if preset.is_dark() { WHITE } else { Rgb(0) };
            for wallpaper in Wallpaper::ALL {
                for base in [p.sidebar, p.message_received, p.message_sent] {
                    for stop in [
                        base.mix(wallpaper.reflection(&p), 0.06).mix(WHITE, 0.025),
                        base.mix(p.background, 0.25),
                    ] {
                        let opacity = clear_stop(stop, worst, &inks);
                        assert!((0.87..1.).contains(&opacity));
                        for rear in [WHITE, Rgb(0), Rgb(0xff00ff), Rgb(0x00ffff)] {
                            assert!(
                                inks.iter()
                                    .all(|&c| readable(c, stop.mix(rear, 1. - opacity)))
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn frosted_panels_keep_controls_readable_across_wallpaper_crops() {
        for preset in [Preset::LiquidGlassDark, Preset::LiquidGlassLight] {
            let p = preset.palette();
            for wallpaper in Wallpaper::ALL {
                for (stop, alpha) in frosted_stops(preset, p, wallpaper) {
                    for rear in [WHITE, Rgb(0)] {
                        for ink in [
                            p.foreground,
                            p.muted_foreground,
                            p.subtle_foreground,
                            p.primary,
                            p.danger,
                        ] {
                            assert!(
                                readable(ink, stop.mix(rear, 1. - alpha)),
                                "{preset:?} {wallpaper:?} {ink} over {stop} at {alpha}"
                            );
                        }
                    }
                }
            }
        }
    }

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
