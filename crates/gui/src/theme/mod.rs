//! Product theme.
//!
//! The palette is registered once into gpui-component's `Theme` global, so
//! every surface — ours and the library's own controls — reads the same tokens
//! through `cx.theme()`. Rendering code must not name a colour directly: a
//! literal in a component is invisible to theme switching and drifts from the
//! rest of the UI the moment either side changes.
//!
//! A handful of roles have no equivalent in gpui-component's `ThemeColor`:
//! the ink for monospace metadata, the two message-bubble colours that encode
//! authorship, and the hues assigned to people. Those live in
//! [`ProductTheme`], reached through [`ActiveProductTheme::product`], and are
//! tokens in exactly the same sense — not an excuse for a literal.
//!
//! ```ignore
//! let palette = &cx.product().palette;
//! div().bg(palette.hsla(palette.message_sent))
//! ```
//!
//! Values come from `~/.config/velo/theme.json` layered over a named
//! preset; see [`config`]. Loading cannot fail, so a hand-edited file can
//! never leave the window unreadable.

pub mod accent;
mod apply;
pub mod config;
pub mod doodle;
pub mod liquid_glass;
pub mod material;
pub mod metrics;
pub mod palette;
pub mod quick_reactions;
pub mod wallpaper;
pub mod window_material;

use gpui::{App, Global, Hsla, Pixels, Size, rgb};

pub use config::ThemeSettings;
pub use metrics::Metrics;
pub use palette::{Palette, Preset, Rgb};

/// The two inks a status tick can take: the dull delivered one and the seen
/// one that replaces it.
#[derive(Debug, Clone, Copy)]
pub struct TickInks {
    pub delivered: Rgb,
    pub read: Rgb,
}

/// Tick inks for each ground the product draws status ticks on, resolved once
/// at install time so the colour search never runs in a render pass.
#[derive(Debug, Clone, Copy)]
pub struct Ticks {
    pub sent: TickInks,
    pub background: TickInks,
    pub sidebar: TickInks,
    pub list_active: TickInks,
    /// On the dark backing over a photo or video.
    pub picture: TickInks,
}

impl TickInks {
    /// The same ticks once their ground has become `ground`.
    fn on(self, palette: Palette, ground: Rgb) -> Self {
        Self {
            read: palette.read_tick(ground, self.delivered),
            ..self
        }
    }
}

/// How opaque the scrim behind a label or control on a picture is. Dense
/// enough that light ink reads over a white one.
pub const PICTURE_BACKING: f32 = 0.78;

impl Ticks {
    fn resolve(palette: Palette, glass: Option<&material::Glass>) -> Self {
        let (sent_delivered, sent_ground) = match glass {
            Some(glass) => (palette.muted_foreground, glass.sent_ground),
            None => (palette.bubble_tick(), palette.message_sent),
        };
        let off = |ground: Rgb| TickInks {
            delivered: palette.subtle_foreground,
            read: palette.read_tick(ground, palette.subtle_foreground),
        };
        // A white picture is the hardest one for light ink.
        let picture = Rgb(0xffffff).mix(palette.scrim, PICTURE_BACKING);
        let sent_read = palette.read_tick(sent_ground, sent_delivered);
        Self {
            sent: TickInks {
                delivered: sent_delivered,
                read: sent_read,
            },
            background: off(palette.background),
            sidebar: off(palette.sidebar),
            list_active: off(palette.list_active),
            picture: TickInks {
                delivered: palette.on_scrim,
                read: palette.picture_read_tick(sent_read, picture, palette.on_scrim),
            },
        }
    }
}

/// The product tokens that gpui-component's `Theme` has no field for, plus the
/// resolved scale and the provenance Settings needs to explain itself.
pub struct ProductTheme {
    pub palette: Palette,
    pub glass: Option<material::Glass>,
    /// Delivered and read tick inks, precomputed for the grounds ticks use.
    pub ticks: Ticks,
    /// Links and mentions on a sent bubble, precomputed like the ticks.
    pub sent_link: Rgb,
    /// The same on a received one.
    pub received_link: Rgb,
    /// The scale in force: the base font the user asked for, fitted to the
    /// window. Everything drawn reads this one.
    pub metrics: Metrics,
    /// The base font as it is written in the file, before the window had a
    /// say. Settings shows and saves this — a scale the window imposed is not
    /// a preference to write back.
    base_font_size: f32,
    language: crate::i18n::Language,
    language_auto: bool,
    /// What the window's size did to that base. Kept so a theme reload — a
    /// palette edit, a font-size step — does not silently restore a design
    /// scale the screen has no room for.
    fit: f32,
    pub preset: Preset,
    favourites: Vec<Preset>,
    recent: Vec<Preset>,
    /// The manual theme. `preset` and `palette` above are what is drawn,
    /// which differs while following the system; Settings saves these.
    chosen_preset: Preset,
    chosen_palette: Palette,
    /// The accent is the system's, and what that is now. `None` where the
    /// system has none to read, or before [`watch_system_accent`] looked.
    follow_accent: bool,
    pub system_accent: Option<Rgb>,
    /// The follow-system choice, carried so Settings and reloads keep it.
    follow_system: bool,
    light_theme: Preset,
    dark_theme: Preset,
    /// What the conversation is drawn on.
    pub wallpaper: wallpaper::Wallpaper,
    pub doodle_size: doodle::DoodleSize,
    /// The emoji offered first when reacting, in order.
    pub quick_reactions: Vec<&'static str>,
    /// How much the interface moves.
    pub motion: crate::motion::MotionLevel,
    pub reduce_transparency: bool,
    /// The material chosen for ordinary themes, and how far it shows.
    pub window_material: window_material::WindowMaterial,
    pub see_through: window_material::SeeThrough,
    /// That material in force, or `None` while the window is opaque.
    pub window: Option<material::Window>,
    /// The system's own answer to see-through windows, as last asked.
    pub system_effects: bool,
    /// The side rail's saved width, carried so a Settings save keeps it.
    rail_expanded: bool,
    /// The chat list's, for the same reason.
    chat_list_width: Option<f32>,
    /// Whatever the config file asked for that could not be honoured. Empty
    /// when the file is absent or fully applied.
    pub problems: Vec<String>,
    /// Where the theme document is kept, or `None` when there is nowhere to
    /// keep one. A description rather than a path: on the web it is not one.
    pub location: Option<String>,
    /// The document's version when the current palette was read from it, so
    /// an edit made outside the app can be noticed without re-parsing every
    /// tick. Moved only by a read: an install of settings this process
    /// already had must carry the old version forward, or it claims to have
    /// read an edit it never looked at.
    pub loaded_at: Option<config::Revision>,
}

impl Global for ProductTheme {}

impl ProductTheme {
    fn from_settings(
        settings: ThemeSettings,
        system_dark: bool,
        system_accent: Option<Rgb>,
        fit: f32,
        metrics: Metrics,
        loaded_at: Option<config::Revision>,
    ) -> Self {
        let location = config::config_location();
        let drawn = settings.drawn(system_dark, system_accent);
        let glass = if settings.reduce_transparency {
            None
        } else {
            material::Glass::resolve(drawn.preset, drawn.palette, settings.wallpaper)
        };
        let ticks = Ticks::resolve(drawn.palette, glass.as_ref());
        let received_link = drawn.palette.bubble_link(
            glass
                .as_ref()
                .map_or(drawn.palette.message_received, |glass| {
                    glass.received_ground
                }),
        );
        let sent_link = drawn.palette.bubble_link(
            glass
                .as_ref()
                .map_or(drawn.palette.message_sent, |glass| glass.sent_ground),
        );
        Self {
            chosen_preset: settings.preset,
            chosen_palette: settings.palette,
            follow_accent: settings.follow_accent,
            system_accent,
            metrics,
            base_font_size: settings.font_size,
            language: settings.language,
            language_auto: settings.language_auto,
            fit,
            palette: drawn.palette,
            glass,
            ticks,
            sent_link,
            received_link,
            preset: drawn.preset,
            favourites: settings.favourites,
            recent: settings.recent,
            follow_system: settings.follow_system,
            light_theme: settings.light_theme,
            dark_theme: settings.dark_theme,
            wallpaper: settings.wallpaper,
            doodle_size: settings.doodle_size,
            quick_reactions: settings.quick_reactions,
            motion: settings.motion,
            reduce_transparency: settings.reduce_transparency,
            window_material: settings.window_material,
            see_through: settings.see_through,
            window: None,
            system_effects: false,
            rail_expanded: settings.rail_expanded,
            chat_list_width: settings.chat_list_width,
            problems: settings.problems,
            location,
            loaded_at,
        }
    }

    /// The settings that produced this theme, for the Settings editor to show
    /// and write back.
    pub fn settings(&self) -> ThemeSettings {
        ThemeSettings {
            preset: self.chosen_preset,
            favourites: self.favourites.clone(),
            recent: self.recent.clone(),
            follow_system: self.follow_system,
            light_theme: self.light_theme,
            dark_theme: self.dark_theme,
            palette: self.chosen_palette,
            follow_accent: self.follow_accent,
            density: self.metrics.density(),
            font_size: self.base_font_size,
            message_scale: self.metrics.message_scale,
            language: self.language,
            language_auto: self.language_auto,
            wallpaper: self.wallpaper,
            doodle_size: self.doodle_size,
            quick_reactions: self.quick_reactions.clone(),
            motion: self.motion,
            reduce_transparency: self.reduce_transparency,
            window_material: self.window_material,
            see_through: self.see_through,
            rail_expanded: self.rail_expanded,
            chat_list_width: self.chat_list_width,
            problems: self.problems.clone(),
        }
    }

    /// The accent on screen, or `None` for a colour that is no accent of
    /// ours.
    pub fn accent(&self) -> Option<accent::Accent> {
        self.system_accent
            .filter(|_| self.follow_accent && crate::app::settings::is_classic(self.preset))
            .map(accent::Accent::System)
            .or_else(|| accent::Accent::of(&self.palette, self.preset.is_dark()))
    }

    /// A palette colour as gpui's colour type.
    pub fn hsla(&self, colour: Rgb) -> Hsla {
        rgb(colour.0).into()
    }

    /// The tile that quotes `sender` in a bubble of ours or of someone else.
    pub fn quote_tile(&self, outgoing: bool, sender: &str) -> palette::QuoteTile {
        let ground = match &self.glass {
            Some(glass) => glass.ground(outgoing),
            None if outgoing => self.palette.message_sent,
            None => self.palette.message_received,
        };
        self.palette
            .quote_tile(ground, self.palette.speaker(sender))
    }

    /// The hue standing for an identity — a group sender, an avatar, a
    /// participant in a call grid.
    pub fn speaker(&self, identity: &str) -> Hsla {
        self.hsla(self.palette.speaker(identity))
    }
}

/// Reading the product tokens off any context that can reach globals.
///
/// Deliberately mirrors gpui-component's `ActiveTheme` so a component reads
/// `cx.theme()` for the shared roles and `cx.product()` for ours, without
/// having to know which is which beyond the name.
pub trait ActiveProductTheme {
    fn product(&self) -> &ProductTheme;
}

impl ActiveProductTheme for App {
    fn product(&self) -> &ProductTheme {
        self.global::<ProductTheme>()
    }
}

/// Load `theme.json` and install it. Call once during startup, after
/// `gpui_component::init`.
pub fn init(cx: &mut App) {
    // Stamped before the read, not after: an edit that lands while the file
    // is being parsed then shows a newer time than this one and is picked up
    // by the next poll, where a stamp taken afterwards would have claimed to
    // have already read it.
    let loaded_at = config::revision();
    let settings = config::load();
    for problem in &settings.problems {
        log::warn!("theme.json: {problem}");
    }
    install_resolved(settings, 1.0, loaded_at, cx);
}

/// Install a resolved theme, replacing whatever is active.
///
/// Used by startup, by the Settings editor, and by [`reload_if_changed`]. The
/// caller refreshes the window: the base font is the rem reference, so frames
/// already laid out against the previous one are stale.
pub fn install(settings: ThemeSettings, cx: &mut App) {
    for problem in &settings.problems {
        log::warn!("theme.json: {problem}");
    }
    let current = cx.global::<ProductTheme>();
    // Whatever the window last imposed, carried across. A palette edit is not
    // news about the screen's size, and reinstalling at full scale would put
    // a handheld back into a design it cannot fit until the next resize —
    // which, on a device whose window never resizes, is never.
    let fit = current.fit;
    // And so is the stamp: these settings came from memory — a preset picked
    // in the editor, a font size stepped — not from a read of the file. See
    // [`install_resolved`].
    let loaded_at = current.loaded_at;
    install_resolved(settings, fit, loaded_at, cx);
}

/// Remember how wide the chat list was dragged, `None` for the usual width.
///
/// The theme in force learns it as well: Settings writes from that, and one
/// opened before the file is read again would put the old width back.
pub fn remember_chat_list_width(width: Option<f32>, cx: &mut App) {
    cx.global_mut::<ProductTheme>().chat_list_width = width;
    let mut saved = config::load();
    if saved.chat_list_width == width {
        return;
    }
    // A document with a mistake in it reads as the defaults. Writing those
    // back would cost its author everything else in it.
    if !saved.problems.is_empty() {
        log::warn!("the chat list's width was not remembered: theme.json has a problem");
        return;
    }
    saved.chat_list_width = width;
    if let Err(error) = config::save(&saved) {
        log::warn!("the chat list's width was not remembered: {error}");
    }
}

/// Fold a window's size into the design scale.
///
/// The one place a viewport reaches the theme. Called from the root's render
/// pass, because that is where the window's size is a fact rather than an
/// event, and it answers whether anything moved so the caller can refresh a
/// window whose frames were laid out against the previous scale.
pub fn fit_to_viewport(viewport: Size<Pixels>, cx: &mut App) -> bool {
    let fit = metrics::viewport_fit(viewport);
    let current = cx.global::<ProductTheme>();
    if (current.fit - fit).abs() < f32::EPSILON {
        return false;
    }
    let (settings, loaded_at) = (current.settings(), current.loaded_at);
    install_resolved(settings, fit, loaded_at, cx);
    true
}

/// Install settings that are already resolved, at a known fit and under a
/// known stamp.
///
/// The stamp is passed in rather than taken from the file here, because only
/// a *read* of the file may claim to have read it: a reinstall of settings
/// this process already had — a viewport fit crossing a step, a preset picked
/// in the editor — that stamped itself with the document's current version would
/// answer "already loaded" for an edit it never looked at, and
/// [`reload_if_changed`] would skip it for the life of the process.
fn install_resolved(
    settings: ThemeSettings,
    fit: f32,
    loaded_at: Option<config::Revision>,
    cx: &mut App,
) {
    // Resolved once and handed to both. `Metrics` is what bounds a base font
    // — the fit can take the smallest configurable one under the floor where
    // every hairline and focus ring stops resolving — and a second multiplied
    // value computed beside it is a second answer: the library's buttons
    // would then sit at 7.7px in a header our own chrome drew at 10.
    if crate::i18n::Language::current() != settings.language {
        settings.language.activate();
        crate::platform::app_menu::retitle(cx);
    }
    gpui::set_right_to_left(settings.language.right_to_left());
    crate::platform::locale::apply(settings.language.code());
    // GPUI Kit ships its own translated control strings under regional tags.
    // What it does not have, it shows in English.
    gpui_component::set_locale(match settings.language.code() {
        "pt" => "pt-BR",
        "zh" => "zh-CN",
        code => code,
    });
    let metrics = Metrics::new(settings.font_size * fit, settings.density)
        .with_message_scale(settings.message_scale);
    if settings.wallpaper.doodle().is_none() {
        doodle::release(cx);
    }
    let system_dark = system_is_dark(cx);
    let system_accent = cx
        .try_global::<ProductTheme>()
        .and_then(|current| current.system_accent);
    let drawn = settings.drawn(system_dark, system_accent);
    apply::apply(&drawn, metrics.rem_size(), cx);
    cx.set_global(ProductTheme::from_settings(
        settings,
        system_dark,
        system_accent,
        fit,
        metrics,
        loaded_at,
    ));
    material::refresh_backdrop(cx);
}

/// Whether the operating system is currently in dark mode.
pub fn system_is_dark(cx: &App) -> bool {
    matches!(
        cx.window_appearance(),
        gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
    )
}

/// Re-theme after the system switched light/dark, when following it.
///
/// Returns whether the theme was replaced, so the caller can refresh.
pub fn follow_appearance(cx: &mut App) -> bool {
    let current = cx.global::<ProductTheme>();
    if !current.follow_system {
        return false;
    }
    let (settings, fit, loaded_at) = (current.settings(), current.fit, current.loaded_at);
    let drawn = settings.drawn(system_is_dark(cx), current.system_accent);
    if drawn.preset == current.preset && drawn.palette == current.palette {
        return false;
    }
    install_resolved(settings, fit, loaded_at, cx);
    true
}

/// Read the system's accent colour, and keep up with it from now on. Call
/// once during startup, after [`init`].
pub fn watch_system_accent(cx: &mut App) {
    use crate::platform::accent;
    set_system_accent(accent::current(), cx);
    // One permit however many times the system says so: a single change of
    // colour is announced several times over.
    let changed = std::sync::Arc::new(tokio::sync::Notify::new());
    let announce = changed.clone();
    if !accent::watch(move || announce.notify_one()) {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            changed.notified().await;
            cx.update(|cx| {
                if set_system_accent(accent::current(), cx) {
                    cx.refresh_windows();
                }
            });
        }
    })
    .detach();
}

/// Take `colour` as the system's accent, re-theming if it is being followed.
///
/// Returns whether it moved, so the caller can refresh: the picker shows the
/// colour even while another accent is worn.
pub fn set_system_accent(colour: Option<Rgb>, cx: &mut App) -> bool {
    let current = cx.global_mut::<ProductTheme>();
    if current.system_accent == colour {
        return false;
    }
    current.system_accent = colour;
    if current.follow_accent {
        let (settings, fit, loaded_at) = (current.settings(), current.fit, current.loaded_at);
        install_resolved(settings, fit, loaded_at, cx);
    }
    true
}

/// Whether there is a `theme.json` worth polling at all.
///
/// No file means nothing can change, and the poll can stop.
pub fn watches_a_file(cx: &App) -> bool {
    cx.global::<ProductTheme>().location.is_some()
}

/// Reinstall the theme if the file changed on disk since it was last read.
///
/// Polling rather than watching is deliberate: a watcher would be a new
/// dependency and a platform surface of its own for a file that changes when a
/// person saves it in an editor. The check is a `stat`, and it only reparses
/// when the stamp actually moves.
///
/// Returns whether the theme was replaced, so the caller knows to refresh.
pub fn reload_if_changed(cx: &mut App) -> bool {
    if cx.global::<ProductTheme>().location.is_none() {
        return false;
    }
    let modified = config::revision();
    if modified == cx.global::<ProductTheme>().loaded_at {
        return false;
    }
    let settings = config::load();
    for problem in &settings.problems {
        log::warn!("theme.json: {problem}");
    }
    // The stamp this decision was made against, not a second `stat` after the
    // read: a save landing between the two would otherwise be recorded as
    // read and never picked up.
    let fit = cx.global::<ProductTheme>().fit;
    install_resolved(settings, fit, modified, cx);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_keeps_manual_preset() {
        let manual = config::ThemeSettings {
            preset: Preset::Dracula,
            palette: Preset::Dracula.palette(),
            follow_system: true,
            light_theme: Preset::GitHubLight,
            dark_theme: Preset::Nord,
            ..config::ThemeSettings::default()
        };
        let metrics = Metrics::new(16.0, manual.density);
        let product = ProductTheme::from_settings(manual, false, None, 1.0, metrics, None);
        assert_eq!(product.preset, Preset::GitHubLight);
        assert_eq!(product.palette, Preset::GitHubLight.palette());
        let back = product.settings();
        assert_eq!(back.preset, Preset::Dracula);
        assert_eq!(back.palette, Preset::Dracula.palette());
        assert!(back.follow_system);
        assert_eq!(
            (back.light_theme, back.dark_theme),
            (Preset::GitHubLight, Preset::Nord)
        );
    }

    #[gpui::test]
    fn a_new_system_accent_repaints_only_what_follows_it(cx: &mut gpui::TestAppContext) {
        use accent::Accent;
        cx.update(|cx| {
            gpui_component::init(cx);
            init(cx);
            let mut settings = config::ThemeSettings::default();
            install(settings.clone(), cx);
            let green = cx.product().palette;

            let (blue, red) = (Rgb(0x0078d4), Rgb(0xe81123));
            assert!(set_system_accent(Some(blue), cx));
            assert!(!set_system_accent(Some(blue), cx), "said twice, moved once");
            assert_eq!(cx.product().palette, green);
            assert_eq!(cx.product().accent(), Some(Accent::Green));

            settings.choose_accent(Accent::System(blue));
            install(settings, cx);
            for colour in [blue, red] {
                set_system_accent(Some(colour), cx);
                let mut expected = green;
                Accent::System(colour).apply(&mut expected, true);
                assert_eq!(cx.product().palette, expected);
                assert_eq!(cx.product().accent(), Some(Accent::System(colour)));
                assert_eq!(cx.product().settings().palette, green, "nothing to save");
            }
        });
    }

    #[test]
    fn the_time_over_a_picture_reads_on_any_picture() {
        for preset in Preset::ALL {
            let palette = preset.palette();
            let ticks = Ticks::resolve(palette, None);
            let inks = ticks.picture;
            assert!(
                inks.read.distance(inks.delivered) >= 80.0,
                "{}: read {} and delivered {} look alike",
                preset.id(),
                inks.read,
                inks.delivered
            );
            // The same colour as on the bubble above it, unless that is white.
            let hue = |ink: Rgb| {
                let ink: Hsla = rgb(ink.0).into();
                (ink.s > 0.2).then_some(ink.h)
            };
            if ticks.sent.read.distance(inks.delivered) >= 80.0
                && let (Some(bubble), Some(picture)) = (hue(ticks.sent.read), hue(inks.read))
            {
                let apart = (bubble - picture).abs();
                assert!(
                    apart.min(1.0 - apart) < 0.02,
                    "{}: read is {} on a bubble and {} on a picture",
                    preset.id(),
                    ticks.sent.read,
                    inks.read
                );
            }
            for picture in [Rgb(0xffffff), Rgb(0x808080), Rgb(0)] {
                let ground = picture.mix(palette.scrim, PICTURE_BACKING);
                for ink in [inks.delivered, inks.read] {
                    let ratio = ink.contrast(ground);
                    assert!(
                        ratio >= 4.5,
                        "{}: {ink} over {picture} is {ratio:.2}:1",
                        preset.id()
                    );
                }
            }
        }
    }
}
