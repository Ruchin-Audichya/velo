//! Native blur is applied once per window transition. A dark backing limits
//! light transmitted from the desktop even over white. No screen capture.
//! Other compositors keep the opaque base and in-app wallpaper reflections.
//!
//! An ordinary theme can have a material behind it too, by choice. Which one,
//! and how thin the theme's tint over it may be, is [`super::window_material`];
//! what is drawn see-through because of it is [`ground`].

use gpui::{App, Background, Hsla, linear_color_stop, linear_gradient};

use super::{
    ActiveProductTheme as _, Palette, Preset, Rgb,
    wallpaper::Wallpaper,
    window_material::{SeeThrough, Tint},
};
use crate::platform::backdrop::{self, Backdrop};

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

/// The glass presets ask only Windows for a backdrop.
const SYSTEM_EFFECTS: bool = cfg!(windows);

// Neutral carbon under the glass lets more colour through than the
// regular navy base at the same maximum luminance.
const BACKING: Rgb = Rgb(0x010306);
const TRANSMISSION: f32 = 0.16;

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
    window_backdrop(cx).appearance
}

/// What the window has to be made of for the theme in force.
pub fn window_backdrop(cx: &App) -> Backdrop {
    let product = cx.product();
    if product.window.is_some() {
        return product.window_material.backdrop(product.preset.is_dark());
    }
    Backdrop {
        appearance: appearance_for(native_enabled(cx)),
        ..Backdrop::default()
    }
}

fn appearance_for(native: bool) -> gpui::WindowBackgroundAppearance {
    if native {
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
    product.system_effects = backdrop::allowed();
    // Re-focusing a Clear window must never undo the saved accessibility choice.
    if product.reduce_transparency {
        return;
    }
    // Liquid surfaces sample our wallpaper, never other applications.
    // Keep the window opaque even when the OS allows transparency.
    if product.preset.is_liquid() {
        let p = product.palette;
        if SYSTEM_EFFECTS && !product.system_effects {
            product.glass = None;
            product.ticks = super::Ticks::resolve(p, None);
        } else if product.glass.is_none() {
            let glass = Glass::resolve(product.preset, p, product.wallpaper);
            product.ticks = super::Ticks::resolve(p, glass.as_ref());
            product.glass = glass;
        }
        let fill = super::liquid_glass::backing(product.preset, false);
        cx.global_mut::<gpui_component::theme::Theme>()
            .tokens
            .background
            .background = fill.into();
        return;
    }
    let p = product.palette;
    let Some(glass) = product.glass.as_mut() else {
        // An ordinary theme, or a glass one on Plain, which stays opaque.
        product.window = (product.system_effects
            && !product.preset.is_glass()
            && product.window_material.works_on(backdrop::desktop()))
        .then(|| product.window_material.tint(&p, product.preset.is_dark()))
        .flatten()
        .map(|tint| Window {
            tint,
            reach: product.see_through,
            selected: selected_over_material(&p),
        });
        product.ticks = super::Ticks::resolve(p, None);
        let mut fill = ink(p.background);
        if let Some(window) = &product.window {
            fill = ink(window.tint.colour).opacity(window.tint.opacity);
            if window.shows(Area::Lists) {
                product.ticks.sidebar = product.ticks.sidebar.on(p, window.tint.ground);
                product.ticks.list_active = product.ticks.list_active.on(p, window.selected);
            }
        }
        cx.global_mut::<gpui_component::theme::Theme>()
            .tokens
            .background
            .background = fill.into();
        return;
    };
    glass.native = SYSTEM_EFFECTS && safe_backing(p) && product.system_effects;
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

/// The surface of a list or a side panel.
pub fn panel(cx: &App, fallback: Hsla) -> Background {
    panel_in(Area::Lists, cx, fallback)
}

/// The surface of a panel in another part of the window.
pub fn panel_in(area: Area, cx: &App, fallback: Hsla) -> Background {
    cx.product()
        .glass
        .as_ref()
        .map_or_else(|| ground(area, cx, fallback).into(), Glass::panel)
}

/// The material behind an ordinary theme, once it is known to be possible.
pub struct Window {
    tint: Tint,
    reach: SeeThrough,
    selected: Rgb,
}

/// The selected row's own colour, a step stronger. The theme picks it against
/// its sidebar, and a material can bring the sidebar almost up to it.
fn selected_over_material(p: &Palette) -> Rgb {
    (1..=8)
        .map(|step| p.list_active.mix(p.foreground, step as f32 / 100.0))
        .take_while(|&row| {
            [p.muted_foreground, p.subtle_foreground, p.primary]
                .into_iter()
                .all(|ink| readable(ink, row))
        })
        .last()
        .unwrap_or(p.list_active)
}

/// The solid colours of the window's frame, a step away from the panels'.
///
/// The palettes give the sidebar and the conversation one colour, which is
/// right for panes side by side and leaves nothing for a capsule or a window
/// to float on. So the ground is the sidebar's colour taken a little back,
/// never so far that an ink on it stops being readable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub ground: Rgb,
    pub capsule: Rgb,
    pub selected: Rgb,
}

impl Frame {
    pub(super) fn of(p: &Palette) -> Self {
        let inks = [
            p.foreground,
            p.muted_foreground,
            p.subtle_foreground,
            p.primary,
            p.danger,
        ];
        // What a custom palette never had is not asked of its ground either.
        let keeps = |surface: Rgb| {
            inks.iter()
                .all(|ink| ink.contrast(surface) >= ink.contrast(p.sidebar).min(4.5))
        };
        let dark = p.foreground.luminance() > p.sidebar.luminance();
        let (back, furthest) = if dark {
            (Rgb(0), 28)
        } else {
            (p.foreground, 7)
        };
        let ground = (1..=furthest)
            .rev()
            .map(|step| p.sidebar.mix(back, step as f32 / 100.0))
            .find(|&ground| keeps(ground))
            .unwrap_or(p.sidebar);
        let capsule = if dark {
            p.sidebar.mix(p.foreground, 0.03).mix(p.primary, 0.05)
        } else {
            p.elevated
        };
        Self {
            ground,
            capsule: if keeps(capsule) { capsule } else { p.sidebar },
            // A light theme's selected grey is the ground's own.
            selected: if p.list_active.contrast(ground) < 1.1 {
                p.elevated
            } else {
                p.list_active
            },
        }
    }
}

/// The ground of the selected row in a list, which is solid in any window.
pub fn selected_row(cx: &App) -> Hsla {
    let product = cx.product();
    match &product.window {
        Some(window) if window.shows(Area::Lists) => ink(window.selected),
        _ if product.glass.is_some() => ink(product.palette.list_active),
        _ => ink(product.frame.selected),
    }
}

/// A row under the pointer, half way to the selected one. The palettes' own
/// colour for it belongs to the panels, and on the light ground it is lost.
pub fn hovered_row(cx: &App) -> Hsla {
    if cx.product().glass.is_some() {
        ink(cx.product().palette.list_hover)
    } else {
        selected_row(cx).opacity(0.5)
    }
}

/// The colour a list's rows stand on, for what is ringed in it.
pub fn list_ground(cx: &App) -> Hsla {
    let product = cx.product();
    ink(if product.glass.is_some() {
        product.palette.sidebar
    } else {
        product.frame.ground
    })
}

/// The ground of the whole window, title row included.
pub fn window_ground(cx: &App) -> Background {
    panel_in(Area::Frame, cx, ink(cx.product().frame.ground))
}

/// What the lists need under them where the material is to show in the frame
/// alone. In every other window they stand on its ground.
pub fn list_backing(cx: &App) -> Option<Hsla> {
    let window = cx.product().window.as_ref()?;
    (!window.shows(Area::Lists)).then(|| list_ground(cx))
}

/// The surface of the rail's capsule.
pub fn rail_surface(cx: &App) -> Background {
    let product = cx.product();
    match (&product.glass, &product.window) {
        (Some(glass), _) => glass.panel(),
        (None, Some(_)) => ink(product.palette.primary).opacity(0.07).into(),
        (None, None) => ink(product.frame.capsule).into(),
    }
}

/// The colour that comes to, for what has to be readable on it.
pub fn rail_colour(cx: &App) -> Rgb {
    let product = cx.product();
    match (&product.glass, &product.window) {
        (Some(_), _) => product.palette.sidebar,
        (None, Some(window)) => window.tint.colour,
        (None, None) => product.frame.capsule,
    }
}

/// What cuts a number out of the icon under it.
///
/// A rail that lets something show has no colour of its own to repeat, so
/// there the ring is a second, nearly solid coat of the same material: enough
/// to hide the icon, and close enough to the rail not to be seen beside it.
pub fn rail_ring(cx: &App) -> Background {
    const COAT: f32 = 0.92;
    let product = cx.product();
    match (&product.glass, &product.window) {
        (Some(glass), _) if glass.native => {
            let reflection = product.wallpaper.reflection(&product.palette);
            ink(BACKING.mix(reflection, 0.1)).opacity(COAT).into()
        }
        (Some(glass), _) => glass.panel(),
        (None, Some(window)) => ink(window.tint.colour.mix(product.palette.primary, 0.07))
            .opacity(COAT)
            .into(),
        (None, None) => ink(product.frame.capsule).into(),
    }
}

/// Behind the item of the rail that is on screen, whose icon has the accent.
pub fn rail_selected(cx: &App) -> Hsla {
    let p = &cx.product().palette;
    let dark = p.foreground.luminance() > p.sidebar.luminance();
    ink(p.primary).opacity(if dark { 0.2 } else { 0.14 })
}

/// Behind the one under the pointer.
pub fn rail_hovered(cx: &App) -> Hsla {
    ink(cx.product().palette.foreground).opacity(0.08)
}

impl Window {
    fn shows(&self, area: Area) -> bool {
        match area {
            Area::Frame => true,
            Area::Lists => self.reach != SeeThrough::Frame,
            Area::Conversation | Area::Page => self.reach == SeeThrough::Everything,
        }
    }
}

/// The parts of the window that can let its material show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    /// The title strip and the side rail.
    Frame,
    /// Lists and side panels.
    Lists,
    /// The column a conversation is in, which draws surfaces of its own.
    Conversation,
    /// Anything that is read: the chat's wallpaper, its header, Settings.
    Page,
}

/// How solid a page is over the tint every see-through part already has.
const PAGE: f32 = 0.45;

/// `solid`, or what is left of it where the window's material shows.
///
/// The tint itself is painted once, behind everything, so a frame or a list
/// has nothing to add to it.
pub fn ground(area: Area, cx: &App, solid: Hsla) -> Hsla {
    match &cx.product().window {
        Some(window) if window.shows(area) => match area {
            Area::Page => solid.opacity(PAGE),
            _ => gpui::transparent_black(),
        },
        _ => solid,
    }
}

/// Whether the window's material shows in `area`.
pub fn shows(area: Area, cx: &App) -> bool {
    cx.product()
        .window
        .as_ref()
        .is_some_and(|window| window.shows(area))
}

/// How opaque the chat's wallpaper is painted. Pictures are left whole: seen
/// through one another, a photograph and a desktop are neither.
pub fn wallpaper_opacity(cx: &App) -> f32 {
    let product = cx.product();
    match &product.window {
        Some(window) if window.shows(Area::Page) && product.wallpaper.image().is_none() => PAGE,
        _ => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_backdrops_never_expose_unfiltered_windows() {
        use gpui::WindowBackgroundAppearance as A;
        assert_eq!(appearance_for(true), A::Blurred);
        assert_eq!(appearance_for(false), A::Opaque);
    }

    #[test]
    fn a_material_reaches_only_the_parts_that_were_chosen() {
        let palette = Preset::ClassicDark.palette();
        let shown = |reach| {
            let window = Window {
                tint: super::super::window_material::WindowMaterial::Mica
                    .tint(&palette, true)
                    .unwrap(),
                reach,
                selected: selected_over_material(&palette),
            };
            [Area::Frame, Area::Lists, Area::Conversation, Area::Page]
                .map(|area| window.shows(area))
        };
        assert_eq!(shown(SeeThrough::Frame), [true, false, false, false]);
        assert_eq!(shown(SeeThrough::Lists), [true, true, false, false]);
        assert_eq!(shown(SeeThrough::Everything), [true; 4]);
    }

    #[gpui::test]
    fn a_solid_window_and_reduced_transparency_draw_the_theme_itself(
        cx: &mut gpui::TestAppContext,
    ) {
        use super::super::{ThemeSettings, window_material::WindowMaterial};
        cx.update(|cx| {
            gpui_component::init(cx);
            super::super::init(cx);
            for (preset, window_material, reduce_transparency) in [
                (Preset::ClassicLight, WindowMaterial::Off, false),
                (Preset::ClassicLight, WindowMaterial::Glass, true),
                (Preset::LiquidGlassDark, WindowMaterial::Glass, false),
            ] {
                super::super::install(
                    ThemeSettings {
                        preset,
                        palette: preset.palette(),
                        window_material,
                        see_through: SeeThrough::Everything,
                        reduce_transparency,
                        ..Default::default()
                    },
                    cx,
                );
                refresh_backdrop(cx);
                let solid = ink(preset.palette().background);
                assert_eq!(window_backdrop(cx), Backdrop::default());
                assert_eq!(ground(Area::Page, cx, solid), solid);
                assert_eq!(wallpaper_opacity(cx), 1.0);
                assert_eq!(
                    gpui_component::theme::Theme::global(cx)
                        .tokens
                        .background
                        .background,
                    solid.into()
                );
            }
        });
    }

    #[test]
    fn the_frame_stands_apart_and_keeps_its_text_readable() {
        for preset in Preset::ALL {
            let p = preset.palette();
            let frame = Frame::of(&p);
            for surface in [frame.ground, frame.capsule] {
                for ink in [p.foreground, p.muted_foreground, p.subtle_foreground] {
                    assert!(
                        ink.contrast(surface) >= ink.contrast(p.sidebar).min(4.5),
                        "{preset:?}: {ink} on {surface}"
                    );
                }
            }
        }
        let dark = Frame::of(&Preset::ClassicDark.palette());
        assert_eq!(dark.ground, Rgb(0x101111));
        assert_eq!(dark.selected, Preset::ClassicDark.palette().list_active);
        let light = Frame::of(&Preset::ClassicLight.palette());
        assert_ne!(light.ground, light.capsule);
        assert_eq!(light.capsule, Rgb(0xffffff));
        assert_eq!(light.selected, Rgb(0xffffff));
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
