//! `theme.json`: the palette as data rather than code.
//!
//! The file is a set of overrides on top of a named preset, never a whole
//! palette. That is what makes it safe to hand-edit: a key the user deletes,
//! misspells or fills with nonsense falls back to the preset instead of
//! leaving a role undefined, so no edit can produce an unreadable window.
//!
//! Loading therefore never fails. [`load`] always returns a usable
//! [`ThemeSettings`]; everything it could not honour comes back alongside it in
//! [`ThemeSettings::problems`] for Settings to show.

use crate::app::settings::is_classic;
use crate::platform::prefs;
use std::collections::BTreeMap;

pub use prefs::Revision;

use serde::{Deserialize, Serialize};

use super::accent::Accent;
use super::doodle::{DoodleSize, UnknownDoodleSizeError};
use super::metrics::Density;
use super::palette::{Palette, Preset, Rgb};
use super::quick_reactions;
use super::window_material::{SeeThrough, WindowMaterial};

/// Base font size in logical pixels, which `Root` turns into the window's
/// `rem` — so this is the application's zoom control, not just body type.
pub const DEFAULT_FONT_SIZE: f32 = 16.0;
/// Bounds on the base font. Below the floor the 1px hairlines and focus rings
/// stop resolving; above the ceiling a 1200px window can no longer show both
/// panes.
pub const MIN_FONT_SIZE: f32 = 11.0;
pub const MAX_FONT_SIZE: f32 = 24.0;

/// Percentages relative to the fitted body size, independent of density.
pub const MESSAGE_SCALES: [u16; 5] = [90, 100, 110, 125, 150];

/// What `colors.primary` says to follow the system's accent colour.
///
/// Written where a colour goes, not as a key of its own: a version of Velo
/// that has never heard of it reports one bad colour and draws the preset's
/// accent, where an unknown key would cost it the whole file.
pub const SYSTEM_ACCENT: &str = "system";

/// The file exactly as it is written on disk.
///
/// Every field is optional so that a two-line file is as valid as a complete
/// one. `deny_unknown_fields` is deliberate at this level: a misspelled
/// *section* is worth reporting, where a misspelled colour inside `colors` is
/// handled per key so one typo cannot discard the rest.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeFile {
    /// Preset to start from. Omitted means the product default.
    pub extends: Option<String>,
    /// Colour roles to override, by the names in [`PALETTE_KEYS`].
    pub colors: BTreeMap<String, String>,
    /// Message bubble colours, which carry authorship rather than a semantic
    /// role and so are named separately from `colors`.
    pub brand: BTreeMap<String, String>,
    /// `compact` or `comfortable`.
    pub density: Option<String>,
    /// Base font size in pixels; the whole rem scale follows it.
    pub font_size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_scale: Option<u16>,
    /// UI language tag. Missing means the language of the computer, and so
    /// does `auto`; a language Velo does not have is shown in English.
    pub language: Option<String>,
    /// The chat wallpaper, by the ids in [`super::wallpaper::Wallpaper`].
    pub wallpaper: Option<String>,
    /// `small`, `medium` or `large`: the drawings of a doodle wallpaper.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doodle_size: Option<String>,
    /// The emoji offered first when reacting, in order. Omitted means the
    /// usual six.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quick_reactions: Option<Vec<String>>,
    /// `off`, `minimal`, `balanced` or `expressive`.
    pub motion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reduce_transparency: Option<bool>,
    /// What an ordinary theme's window is made of, by the ids in
    /// [`super::window_material::WindowMaterial`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_material: Option<String>,
    /// How far it shows: `frame`, `lists` or `everything`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub see_through: Option<String>,
    /// `compact` (icons) or `expanded` (icons and labels).
    pub rail: Option<String>,
    /// How wide the chat list was dragged, in rems, so it follows the font
    /// size like everything else. Absent for the usual width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_list_width: Option<f32>,
    pub favourites: Vec<String>,
    pub recent: Vec<String>,
    /// Follow the system's light/dark appearance with the two presets below.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follow_system: Option<bool>,
    /// Preset used while the system is light. Must be a light preset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light_theme: Option<String>,
    /// Preset used while the system is dark. Must be a dark preset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dark_theme: Option<String>,
    /// `dark` or `light`: the Winter theme, worn over all of the above while
    /// it is the season. After it the key means nothing and is not kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub winter: Option<String>,
}

/// The widths in rems that can be a chat list's at all. The window narrows
/// this further each time it is drawn.
const CHAT_LIST_WIDTHS: std::ops::RangeInclusive<f32> = 1.0..=200.0;

/// The defaults for the two follow-system slots.
pub const DEFAULT_LIGHT_THEME: Preset = Preset::ClassicLight;
pub const DEFAULT_DARK_THEME: Preset = Preset::ClassicDark;

/// A resolved, always-valid theme.
#[derive(Debug, Clone)]
pub struct ThemeSettings {
    pub preset: Preset,
    pub palette: Palette,
    /// The accent is the system's. `palette` keeps the preset's own, and
    /// [`ThemeSettings::drawn`] puts the system's in its place.
    pub follow_accent: bool,
    pub density: Density,
    pub font_size: f32,
    pub message_scale: u16,
    pub language: crate::i18n::Language,
    /// Whether `language` follows the computer rather than a choice.
    pub language_auto: bool,
    pub wallpaper: super::wallpaper::Wallpaper,
    pub doodle_size: DoodleSize,
    pub quick_reactions: Vec<&'static str>,
    pub motion: crate::motion::MotionLevel,
    pub reduce_transparency: bool,
    pub window_material: WindowMaterial,
    pub see_through: SeeThrough,
    /// The side rail shows labels beside its icons.
    pub rail_expanded: bool,
    /// The width the chat list was dragged to, in rems. What is drawn also
    /// depends on the room there is; see `ResponsiveLayout::sidebar_width`.
    pub chat_list_width: Option<f32>,
    pub favourites: Vec<Preset>,
    pub recent: Vec<Preset>,
    /// `preset` and `palette` are the manual choice; while this is on, the
    /// theme drawn is [`ThemeSettings::effective`] instead.
    pub follow_system: bool,
    pub light_theme: Preset,
    pub dark_theme: Preset,
    /// The Winter theme, if it was chosen. `preset`, `palette` and the
    /// follow-system choice stay what they were before it, so there is nothing
    /// to bring back when the season ends. See [`ThemeSettings::worn`].
    pub winter: Option<Preset>,
    /// What the file asked for that could not be honoured, in the order the
    /// keys appear. Empty means the file was fully applied — or absent.
    pub problems: Vec<String>,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        let preset = Preset::default();
        Self {
            preset,
            palette: preset.palette(),
            follow_accent: false,
            density: Density::default(),
            font_size: DEFAULT_FONT_SIZE,
            message_scale: 100,
            language: crate::i18n::Language::of_system(),
            language_auto: true,
            wallpaper: super::wallpaper::Wallpaper::default(),
            doodle_size: DoodleSize::default(),
            quick_reactions: quick_reactions::USUAL.to_vec(),
            motion: crate::motion::MotionLevel::default(),
            reduce_transparency: false,
            window_material: WindowMaterial::default(),
            see_through: SeeThrough::default(),
            rail_expanded: false,
            chat_list_width: None,
            favourites: Vec::new(),
            recent: Vec::new(),
            follow_system: false,
            light_theme: DEFAULT_LIGHT_THEME,
            dark_theme: DEFAULT_DARK_THEME,
            winter: None,
            problems: Vec::new(),
        }
    }
}

/// A follow-system slot: a preset of the right kind, or the default with a
/// problem reported.
fn slot(name: Option<&str>, dark: bool, problems: &mut Vec<String>) -> Preset {
    let (key, fallback) = if dark {
        ("dark_theme", DEFAULT_DARK_THEME)
    } else {
        ("light_theme", DEFAULT_LIGHT_THEME)
    };
    let Some(name) = name else {
        return fallback;
    };
    match name.parse::<Preset>() {
        Ok(preset) if preset.is_winter() => {
            problems.push(format!("{key} {name:?} is only there for a season"));
            fallback
        }
        Ok(preset) if preset.is_dark() == dark => preset,
        Ok(_) => {
            let kind = if dark { "dark" } else { "light" };
            problems.push(format!("{key} {name:?} is not a {kind} theme"));
            fallback
        }
        Err(err) => {
            problems.push(format!("{key}: {err}"));
            fallback
        }
    }
}

/// One of a fixed set of choices by its id, or the default with a problem
/// reported.
fn choice<T: Default + std::str::FromStr<Err: std::fmt::Display>>(
    id: Option<&str>,
    problems: &mut Vec<String>,
) -> T {
    id.map(str::parse)
        .transpose()
        .unwrap_or_else(|err: T::Err| {
            problems.push(err.to_string());
            None
        })
        .unwrap_or_default()
}

fn known_presets(ids: &[String], limit: usize) -> Vec<Preset> {
    let mut result = Vec::new();
    for preset in ids.iter().filter_map(|id| id.parse::<Preset>().ok()) {
        if !result.contains(&preset) {
            result.push(preset);
            if result.len() == limit {
                break;
            }
        }
    }
    result
}

impl ThemeSettings {
    /// Pick one preset to use from now on. Choosing a specific theme stops
    /// following the system, or the pick would have no visible effect.
    ///
    /// The Winter theme goes over what was chosen before and changes none of
    /// it.
    pub fn choose_preset(&mut self, preset: Preset) {
        self.winter = preset.is_winter().then_some(preset);
        if self.winter.is_some() {
            return;
        }
        self.preset = preset;
        self.palette = preset.palette();
        self.follow_accent = false;
        self.follow_system = false;
    }

    /// The Winter theme, while it is chosen and it is the season.
    pub fn worn(&self) -> Option<Preset> {
        self.worn_in(crate::winter::season())
    }

    fn worn_in(&self, season: bool) -> Option<Preset> {
        self.winter.filter(|_| season)
    }

    /// Wear `accent` from now on.
    pub fn choose_accent(&mut self, accent: Accent) {
        self.follow_accent = matches!(accent, Accent::System(_));
        if self.follow_accent {
            let own = self.preset.palette();
            self.palette.primary = own.primary;
            self.palette.ring = own.ring;
            self.palette.message_sent = own.message_sent;
        } else {
            accent.apply(&mut self.palette, self.preset.is_dark());
        }
    }

    pub fn remember_preset(&mut self) {
        let chosen = self.winter.unwrap_or(self.preset);
        self.recent.retain(|preset| *preset != chosen);
        self.recent.insert(0, chosen);
        self.recent.truncate(5);
    }

    /// Resolve a parsed file into a palette, reporting whatever it could not
    /// apply. Pure, so the Settings editor can validate a draft the user has
    /// not saved yet.
    pub fn resolve(file: &ThemeFile) -> Self {
        Self::resolve_in(file, crate::winter::season())
    }

    fn resolve_in(file: &ThemeFile, season: bool) -> Self {
        let mut problems = Vec::new();

        let mut winter = match file.winter.as_deref() {
            None => None,
            Some("dark") => Some(Preset::WinterDark),
            Some("light") => Some(Preset::WinterLight),
            Some(other) => {
                problems.push(format!("winter {other:?} is not dark or light"));
                None
            }
        };

        let preset = match file.extends.as_deref() {
            None => Preset::default(),
            Some(name) => match name.parse::<Preset>() {
                // Written by hand. It has no theme under it to go back to.
                Ok(preset) if preset.is_winter() => {
                    winter = Some(preset);
                    Preset::default()
                }
                Ok(preset) => preset,
                Err(err) => {
                    problems.push(err.to_string());
                    Preset::default()
                }
            },
        };

        let light_theme = slot(file.light_theme.as_deref(), false, &mut problems);
        let dark_theme = slot(file.dark_theme.as_deref(), true, &mut problems);

        let mut colors = file.colors.clone();
        let mut follow_accent = colors.get("primary").is_some_and(|v| v == SYSTEM_ACCENT);
        if follow_accent {
            colors.remove("primary");
            if !is_classic(preset) {
                problems.push(format!(
                    "colors.primary: {SYSTEM_ACCENT:?} works with the Classic themes only"
                ));
                follow_accent = false;
            }
        }

        let mut palette = preset.palette();
        apply_overrides(&mut palette, &colors, PALETTE_KEYS, "colors", &mut problems);
        apply_overrides(
            &mut palette,
            &file.brand,
            BRAND_KEYS,
            "brand",
            &mut problems,
        );

        let density = match file.density.as_deref() {
            None => Density::default(),
            Some(name) => match name.parse::<Density>() {
                Ok(density) => density,
                Err(err) => {
                    problems.push(err.to_string());
                    Density::default()
                }
            },
        };

        let wallpaper = match file.wallpaper.as_deref() {
            None => super::wallpaper::Wallpaper::default(),
            Some(name) => match name.parse::<super::wallpaper::Wallpaper>() {
                Ok(wallpaper) => wallpaper,
                Err(err) => {
                    problems.push(err.to_string());
                    super::wallpaper::Wallpaper::default()
                }
            },
        };

        let doodle_size = match file.doodle_size.as_deref() {
            None => DoodleSize::default(),
            Some(name) => name.parse().unwrap_or_else(|err: UnknownDoodleSizeError| {
                problems.push(err.to_string());
                DoodleSize::default()
            }),
        };

        let quick_reactions =
            quick_reactions::resolve(file.quick_reactions.as_deref(), &mut problems);

        let motion = match file.motion.as_deref() {
            None => crate::motion::MotionLevel::default(),
            Some(name) => crate::motion::MotionLevel::parse(name).unwrap_or_else(|| {
                problems.push(format!(
                    "motion {name:?} is not off, minimal, balanced or expressive"
                ));
                crate::motion::MotionLevel::default()
            }),
        };
        let chosen_language = file.language.as_deref().filter(|tag| *tag != "auto");
        let rail_expanded = match file.rail.as_deref() {
            None | Some("compact") => false,
            Some("expanded") => true,
            Some(other) => {
                problems.push(format!("rail {other:?} is not compact or expanded"));
                false
            }
        };

        let chat_list_width = file.chat_list_width.filter(|width| {
            let usable = CHAT_LIST_WIDTHS.contains(width);
            if !usable {
                problems.push(format!(
                    "chat_list_width {width} is outside {}–{}; using the usual width",
                    CHAT_LIST_WIDTHS.start(),
                    CHAT_LIST_WIDTHS.end()
                ));
            }
            usable
        });

        let window_material = choice(file.window_material.as_deref(), &mut problems);
        let see_through = choice(file.see_through.as_deref(), &mut problems);

        let font_size = match file.font_size {
            None => DEFAULT_FONT_SIZE,
            Some(size) if (MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&size) => size,
            Some(size) => {
                problems.push(format!(
                    "font_size {size} is outside {MIN_FONT_SIZE}–{MAX_FONT_SIZE}; using {DEFAULT_FONT_SIZE}"
                ));
                DEFAULT_FONT_SIZE
            }
        };

        Self {
            preset,
            palette,
            follow_accent,
            density,
            font_size,
            message_scale: match file.message_scale {
                Some(value) if MESSAGE_SCALES.contains(&value) => value,
                Some(value) => {
                    problems.push(format!("unsupported message_scale {value}; using 100"));
                    100
                }
                None => 100,
            },
            language: chosen_language.map_or_else(
                crate::i18n::Language::of_system,
                crate::i18n::Language::parse,
            ),
            language_auto: chosen_language.is_none(),
            wallpaper,
            doodle_size,
            quick_reactions,
            motion,
            reduce_transparency: file.reduce_transparency.unwrap_or_default(),
            window_material,
            see_through,
            rail_expanded,
            chat_list_width,
            favourites: known_presets(&file.favourites, Preset::ALL.len()),
            recent: known_presets(&file.recent, 5),
            follow_system: file.follow_system.unwrap_or_default(),
            light_theme,
            dark_theme,
            winter: winter.filter(|_| season),
            problems,
        }
    }

    /// The theme to draw while the system is `system_dark`: these settings
    /// unchanged unless following the system, otherwise the slot's preset in
    /// its own palette. Hand-edited `colors` are a diff against the manual
    /// preset and stay with it; the Classic accent travels between the two
    /// Classic presets exactly as picking one in Settings does.
    ///
    /// The Winter theme comes before both, in its season.
    pub fn effective(&self, system_dark: bool) -> ThemeSettings {
        self.effective_in(system_dark, crate::winter::season())
    }

    fn effective_in(&self, system_dark: bool, season: bool) -> ThemeSettings {
        let mut out = self.clone();
        if let Some(winter) = self.worn_in(season) {
            out.preset = winter;
            out.palette = winter.palette();
            return out;
        }
        if !self.follow_system {
            return out;
        }
        let target = if system_dark {
            self.dark_theme
        } else {
            self.light_theme
        };
        out.preset = target;
        out.palette = target.palette();
        // The system's accent is put on by `drawn`, over the preset's own.
        let carried = (is_classic(self.preset) && !self.follow_accent)
            .then(|| Accent::of(&self.palette, self.preset.is_dark()))
            .flatten();
        if let Some(accent) = carried.filter(|_| is_classic(target)) {
            accent.apply(&mut out.palette, target.is_dark());
        }
        out
    }

    /// [`Self::effective`], wearing the system's accent if it is followed.
    /// `system_accent` is `None` where the system has none to give, and the
    /// preset's own then stands.
    pub fn drawn(&self, system_dark: bool, system_accent: Option<Rgb>) -> ThemeSettings {
        let mut out = self.effective(system_dark);
        let Some(colour) = system_accent.filter(|_| self.follow_accent && is_classic(out.preset))
        else {
            return out;
        };
        let own = out.preset.palette();
        let named = out.palette;
        Accent::System(colour).apply(&mut out.palette, out.preset.is_dark());
        // A colour somebody wrote beside it in the file is still theirs.
        if named.ring != own.ring {
            out.palette.ring = named.ring;
        }
        if named.message_sent != own.message_sent {
            out.palette.message_sent = named.message_sent;
        }
        out
    }

    /// The file that would reproduce these settings, written as overrides on
    /// the preset so only real departures from it are recorded.
    pub fn to_file(&self) -> ThemeFile {
        let base = self.preset.palette();
        let diff = |keys: &[PaletteKey]| -> BTreeMap<String, String> {
            keys.iter()
                .filter_map(|key| {
                    let value = (key.get)(&self.palette);
                    (value != (key.get)(&base)).then(|| (key.name.to_string(), value.to_string()))
                })
                .collect()
        };

        let mut colors = diff(PALETTE_KEYS);
        if self.follow_accent {
            colors.insert("primary".to_string(), SYSTEM_ACCENT.to_string());
        }

        ThemeFile {
            extends: Some(self.preset.id().to_string()),
            favourites: self.favourites.iter().map(|p| p.id().to_owned()).collect(),
            recent: self.recent.iter().map(|p| p.id().to_owned()).collect(),
            colors,
            brand: diff(BRAND_KEYS),
            density: Some(self.density.id().to_string()),
            font_size: Some(self.font_size),
            // Preserve compatibility with older readers when left at the default.
            message_scale: (self.message_scale != 100).then_some(self.message_scale),
            language: Some(
                if self.language_auto {
                    "auto"
                } else {
                    self.language.code()
                }
                .to_string(),
            ),
            wallpaper: Some(self.wallpaper.id().to_string()),
            // Older readers reject a document with a key they do not know.
            doodle_size: (self.doodle_size != DoodleSize::default())
                .then(|| self.doodle_size.id().to_string()),
            quick_reactions: (self.quick_reactions != quick_reactions::USUAL).then(|| {
                self.quick_reactions
                    .iter()
                    .map(|emoji| (*emoji).to_owned())
                    .collect()
            }),
            motion: Some(self.motion.id().to_string()),
            reduce_transparency: self.reduce_transparency.then_some(true),
            window_material: (self.window_material != WindowMaterial::default())
                .then(|| self.window_material.id().to_string()),
            see_through: (self.see_through != SeeThrough::default())
                .then(|| self.see_through.id().to_string()),
            follow_system: self.follow_system.then_some(true),
            light_theme: (self.light_theme != DEFAULT_LIGHT_THEME)
                .then(|| self.light_theme.id().to_string()),
            dark_theme: (self.dark_theme != DEFAULT_DARK_THEME)
                .then(|| self.dark_theme.id().to_string()),
            // Older readers reject a document with a key they do not know.
            winter: self
                .winter
                .map(|preset| if preset.is_dark() { "dark" } else { "light" }.to_string()),
            chat_list_width: self.chat_list_width,
            rail: Some(
                if self.rail_expanded {
                    "expanded"
                } else {
                    "compact"
                }
                .to_string(),
            ),
        }
    }
}

/// One writable colour role, so the key list, the override pass and the
/// read-back in [`ThemeSettings::to_file`] all derive from one table and
/// cannot drift.
pub struct PaletteKey {
    pub name: &'static str,
    get: fn(&Palette) -> Rgb,
    set: fn(&mut Palette, Rgb),
}

macro_rules! palette_keys {
    ($($name:literal => $field:ident),* $(,)?) => {
        &[$(PaletteKey {
            name: $name,
            get: |palette| palette.$field,
            set: |palette, value| palette.$field = value,
        }),*]
    };
}

/// Semantic roles, in the order Settings lists them.
pub const PALETTE_KEYS: &[PaletteKey] = palette_keys![
    "background" => background,
    "sidebar" => sidebar,
    "secondary" => secondary,
    "elevated" => elevated,
    "foreground" => foreground,
    "muted_foreground" => muted_foreground,
    "subtle_foreground" => subtle_foreground,
    "faint_foreground" => faint_foreground,
    "border" => border,
    "list_hover" => list_hover,
    "list_active" => list_active,
    "primary" => primary,
    "ring" => ring,
    "danger" => danger,
    "warning" => warning,
    "success" => success,
    "info" => info,
    "scrim" => scrim,
    "on_scrim" => on_scrim,
];

/// Authorship colours, addressed under `brand` rather than `colors`.
pub const BRAND_KEYS: &[PaletteKey] = palette_keys![
    "message_sent" => message_sent,
    "message_received" => message_received,
];

fn apply_overrides(
    palette: &mut Palette,
    overrides: &BTreeMap<String, String>,
    keys: &[PaletteKey],
    section: &str,
    problems: &mut Vec<String>,
) {
    for (name, raw) in overrides {
        let Some(key) = keys.iter().find(|key| key.name == name) else {
            problems.push(format!("{section}.{name} is not a known colour role"));
            continue;
        };
        match raw.parse::<Rgb>() {
            Ok(colour) => (key.set)(palette, colour),
            Err(err) => problems.push(format!("{section}.{name}: {err}")),
        }
    }
}

/// Where the theme document is kept, in words a person can act on.
///
/// `None` means there is nowhere to keep one, which is not an error: the
/// product default applies and Settings reports the theme as unavailable
/// rather than offering to edit something that cannot exist.
///
/// A description rather than a path, because on one of the two platforms it
/// is not a path — see [`crate::platform::prefs`].
pub fn config_location() -> Option<String> {
    prefs::location()
}

/// Read and resolve the theme document. A missing one is the default; an
/// unreadable or malformed one is the default plus a problem to show.
pub fn load() -> ThemeSettings {
    match prefs::read() {
        Ok(Some(raw)) => parse(&raw),
        Ok(None) => ThemeSettings::default(),
        Err(problem) => ThemeSettings {
            problems: vec![problem],
            ..ThemeSettings::default()
        },
    }
}

/// Resolve theme text, so the Settings editor validates exactly what `load`
/// would do with the same bytes.
pub fn parse(raw: &str) -> ThemeSettings {
    match serde_json::from_str::<ThemeFile>(raw) {
        Ok(file) => ThemeSettings::resolve(&file),
        Err(err) => ThemeSettings {
            problems: vec![format!("line {}: {}", err.line(), err)],
            ..ThemeSettings::default()
        },
    }
}

/// Write settings back, wherever they are kept.
///
/// Returns where they landed, for the message that says so.
///
/// # Errors
///
/// Nowhere to keep them, or keeping them failed.
pub fn save(settings: &ThemeSettings) -> Result<String, String> {
    let mut json = serde_json::to_string_pretty(&settings.to_file())
        .map_err(|err| format!("this theme cannot be written: {err}"))?;
    json.push('\n');
    prefs::write(&json)?;
    Ok(prefs::location().unwrap_or_else(|| "the theme store".to_string()))
}

/// The theme as it would be written, for showing rather than saving.
///
/// Shares [`save_to`]'s serialization deliberately: a preview built any other
/// way is a second thing to keep in step, and the whole point of showing it is
/// that it is the truth.
pub fn preview(settings: &ThemeSettings) -> String {
    serde_json::to_string_pretty(&settings.to_file())
        .unwrap_or_else(|err| format!("// this theme cannot be written: {err}"))
}

/// The document's current version, used to notice an edit made outside the
/// app. Compared, never interpreted — see [`prefs::Revision`].
pub fn revision() -> Option<prefs::Revision> {
    prefs::revision()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette::{CLASSIC_DARK, TOKYO_NIGHT};

    fn resolve(raw: &str) -> ThemeSettings {
        parse(raw)
    }

    /// Absence resolves to the product default with nothing to report, which
    /// is what makes a first run on a machine with no theme document quiet.
    /// Asserted against the empty document rather than a missing one, because
    /// the store is what decides absence now and a test may not have one.
    #[test]
    fn old_and_unsupported_language_preferences_fall_back_to_english() {
        use crate::i18n::Language;
        for raw in [r#"{}"#, r#"{"language":"nl","font_size":18}"#] {
            let settings = resolve(raw);
            assert_eq!(settings.language, Language::English);
            assert!(settings.problems.is_empty());
        }
        let settings = resolve(r#"{"language":"pt-BR","font_size":18}"#);
        assert_eq!(settings.language, Language::Portuguese);
        assert_eq!(settings.font_size, 18.0);
        let saved = serde_json::to_string(&settings.to_file()).unwrap();
        assert_eq!(parse(&saved).language, Language::Portuguese);

        // Following the computer is not a choice of the language it has today.
        let settings = resolve("{}");
        assert!(settings.language_auto);
        assert!(resolve(&serde_json::to_string(&settings.to_file()).unwrap()).language_auto);
    }

    #[test]
    fn nothing_configured_is_the_product_default() {
        let settings = ThemeSettings::default();
        assert_eq!(settings.preset, Preset::ClassicDark);
        assert_eq!(settings.palette, CLASSIC_DARK);
        assert!(settings.problems.is_empty(), "absence is not a problem");
    }

    #[test]
    fn applies_the_documented_example() {
        let settings = resolve(
            r##"{
                "extends": "tokyo-night",
                "colors": { "primary": "#73daca", "ring": "#7aa2f7" },
                "brand": { "message_sent": "#2b4d4a" },
                "density": "comfortable"
            }"##,
        );
        assert!(settings.problems.is_empty(), "{:?}", settings.problems);
        assert_eq!(settings.palette.primary, Rgb(0x73daca));
        assert_eq!(settings.palette.message_sent, Rgb(0x2b4d4a));
        assert_eq!(settings.density, Density::Comfortable);
    }

    #[test]
    fn missing_keys_fall_back_to_the_preset() {
        let settings = resolve(r##"{ "extends": "tokyo-night-storm" }"##);
        assert_eq!(settings.palette, Preset::TokyoNightStorm.palette());
    }

    #[test]
    fn a_bad_colour_does_not_discard_its_neighbours() {
        let settings =
            resolve(r##"{ "colors": { "primary": "not a colour", "danger": "#ff0000" } }"##);
        assert_eq!(settings.palette.danger, Rgb(0xff0000));
        assert_eq!(
            settings.palette.primary, CLASSIC_DARK.primary,
            "the unparseable key falls back rather than blanking the role"
        );
        assert_eq!(settings.problems.len(), 1);
    }

    #[test]
    fn unknown_role_is_reported_not_fatal() {
        let settings = resolve(r##"{ "colors": { "bakcground": "#000000" } }"##);
        assert_eq!(settings.palette, CLASSIC_DARK);
        assert!(settings.problems[0].contains("bakcground"));
    }

    #[test]
    fn malformed_json_still_yields_a_usable_theme() {
        let settings = resolve("{ this is not json");
        assert_eq!(settings.palette, CLASSIC_DARK);
        assert_eq!(settings.problems.len(), 1);
    }

    #[test]
    fn unknown_preset_falls_back_and_is_reported() {
        let settings = resolve(r##"{ "extends": "not-a-theme" }"##);
        assert_eq!(settings.preset, Preset::ClassicDark);
        assert!(settings.problems[0].contains("not-a-theme"));
    }

    #[test]
    fn font_size_outside_its_bounds_is_refused() {
        let settings = resolve(r##"{ "font_size": 96 }"##);
        assert_eq!(settings.font_size, DEFAULT_FONT_SIZE);
        assert_eq!(settings.problems.len(), 1);
    }

    #[test]
    fn recent_presets_are_distinct_bounded_and_ignore_missing_entries() {
        let mut theme = ThemeSettings::default();
        for preset in Preset::ALL.into_iter().take(7) {
            theme.preset = preset;
            theme.remember_preset();
        }
        theme.preset = Preset::ALL[3];
        theme.remember_preset();
        let mut file = theme.to_file();
        file.recent.insert(0, "missing".into());
        file.recent.insert(1, theme.preset.id().into());
        assert_eq!(
            ThemeSettings::resolve(&file).recent,
            [3, 6, 5, 4, 2].map(|i| Preset::ALL[i])
        );
    }

    #[test]
    fn message_scale_defaults_and_invalid_values_preserve_the_interface() {
        let legacy = resolve(r#"{"font_size":18}"#);
        assert_eq!(legacy.message_scale, 100);
        assert_eq!(legacy.to_file().message_scale, None);
        let invalid = resolve(r#"{"font_size":18,"message_scale":0}"#);
        assert_eq!(invalid.message_scale, 100);
        assert_eq!(invalid.font_size, 18.0);
        assert_eq!(invalid.problems.len(), 1);
    }

    #[test]
    fn settings_round_trip_through_the_file() {
        let mut settings = ThemeSettings {
            preset: Preset::TokyoNightStorm,
            palette: Preset::TokyoNightStorm.palette(),
            follow_accent: false,
            density: Density::Compact,
            font_size: 18.0,
            message_scale: 125,
            language: crate::i18n::Language::Portuguese,
            language_auto: false,
            wallpaper: crate::theme::wallpaper::Wallpaper::Ocean,
            doodle_size: DoodleSize::Small,
            quick_reactions: vec!["🔥", "🎉"],
            motion: crate::motion::MotionLevel::Expressive,
            reduce_transparency: true,
            window_material: WindowMaterial::MicaAlt,
            see_through: SeeThrough::Everything,
            rail_expanded: true,
            chat_list_width: Some(31.5),
            favourites: vec![Preset::ClassicDark],
            recent: vec![Preset::TokyoNightStorm],
            follow_system: false,
            light_theme: DEFAULT_LIGHT_THEME,
            dark_theme: DEFAULT_DARK_THEME,
            winter: None,
            problems: Vec::new(),
        };
        settings.palette.primary = Rgb(0xff00ff);

        let json = serde_json::to_string(&settings.to_file()).unwrap();
        let reloaded = parse(&json);
        assert!(reloaded.reduce_transparency);
        assert_eq!(reloaded.window_material, settings.window_material);
        assert_eq!(reloaded.see_through, settings.see_through);

        assert!(reloaded.problems.is_empty(), "{:?}", reloaded.problems);
        assert_eq!(reloaded.favourites, settings.favourites);
        assert_eq!(reloaded.recent, settings.recent);
        assert_eq!(reloaded.preset, settings.preset);
        assert_eq!(reloaded.palette, settings.palette);
        assert_eq!(reloaded.density, settings.density);
        assert_eq!(reloaded.font_size, settings.font_size);
        assert_eq!(reloaded.message_scale, settings.message_scale);
        assert_eq!(reloaded.language, settings.language);
        assert_eq!(reloaded.wallpaper, settings.wallpaper);
        assert_eq!(reloaded.doodle_size, settings.doodle_size);
        assert_eq!(reloaded.quick_reactions, settings.quick_reactions);
        assert_eq!(reloaded.chat_list_width, settings.chat_list_width);
    }

    /// The usual six are not written, and one emoji this version does not
    /// know costs neither its neighbours nor the rest of the file.
    #[test]
    fn quick_reactions_are_absent_by_default_and_survive_an_unknown_one() {
        assert!(!preview(&ThemeSettings::default()).contains("quick_reactions"));
        let odd = resolve(r#"{ "font_size": 18, "quick_reactions": ["🔥", "?", "🎉"] }"#);
        assert_eq!(odd.quick_reactions, ["🔥", "🎉"]);
        assert_eq!(odd.problems.len(), 1);
        assert_eq!(odd.font_size, 18.0);
        let empty = resolve(r#"{ "quick_reactions": [] }"#);
        assert_eq!(empty.quick_reactions, quick_reactions::USUAL);
        assert!(empty.problems.is_empty());
    }

    /// Older versions refuse a file with a key they do not know, so a list
    /// that was never dragged, or was put back, must not be in it.
    #[test]
    fn the_usual_chat_list_width_leaves_the_file_as_it_was() {
        let json = serde_json::to_string(&ThemeSettings::default().to_file()).unwrap();
        assert!(!json.contains("chat_list_width"), "{json}");
        assert_eq!(parse(&json).chat_list_width, None);
    }

    #[test]
    fn an_impossible_chat_list_width_is_reported_and_not_used() {
        for width in ["0", "-20", "1e9"] {
            let settings = parse(&format!(r#"{{"chat_list_width":{width},"font_size":18}}"#));
            assert_eq!(settings.chat_list_width, None);
            assert_eq!(settings.font_size, 18.0);
            assert_eq!(settings.problems.len(), 1);
        }
    }

    /// Older versions refuse a file with a key they do not know, so an opaque
    /// window must not mention materials at all.
    #[test]
    fn an_opaque_window_leaves_the_file_as_it_was() {
        let json = serde_json::to_string(&ThemeSettings::default().to_file()).unwrap();
        assert!(!json.contains("window_material") && !json.contains("see_through"));
        let old = resolve(r#"{"extends":"classic-light"}"#);
        assert!(old.problems.is_empty());
        assert_eq!(old.window_material, WindowMaterial::Off);
        assert_eq!(old.see_through, SeeThrough::Lists);
    }

    #[test]
    fn an_unknown_material_is_reported_and_leaves_the_window_opaque() {
        let settings = resolve(r#"{"window_material":"vibrancy","see_through":"half"}"#);
        assert_eq!(settings.problems.len(), 2, "{:?}", settings.problems);
        assert_eq!(settings.window_material, WindowMaterial::Off);
        assert_eq!(settings.see_through, SeeThrough::Lists);
    }

    #[test]
    fn only_real_departures_from_the_preset_are_written() {
        let settings = ThemeSettings {
            preset: Preset::TokyoNight,
            palette: TOKYO_NIGHT,
            ..ThemeSettings::default()
        };
        let file = settings.to_file();
        assert!(
            file.colors.is_empty() && file.brand.is_empty(),
            "an untouched preset should not be spelled out key by key"
        );
    }

    /// `scrim`'s own doc says a hand-edited `theme.json` can move it. It was
    /// not in the override table, so "colors.scrim" came back as "is not a
    /// known colour role" on the Appearance screen, with no literal anywhere
    /// to blame for the picture's ground.
    #[test]
    fn the_viewers_ground_can_be_moved_by_hand() {
        let settings = resolve(
            r##"{"extends":"tokyo-night","colors":{"scrim":"#101010","on_scrim":"#f0f0f0"}}"##,
        );
        assert_eq!(settings.problems, Vec::<String>::new());
        assert_eq!(settings.palette.scrim, Rgb(0x101010));
        assert_eq!(settings.palette.on_scrim, Rgb(0xf0f0f0));

        // And written back, or the next save would drop what was typed in.
        let written = settings.to_file();
        assert_eq!(
            written.colors.get("scrim").map(String::as_str),
            Some("#101010")
        );
    }

    #[test]
    fn every_key_in_the_table_is_writable() {
        // Guards the macro: a `get`/`set` pair pointing at different fields
        // would leave the role unchanged here.
        for key in PALETTE_KEYS.iter().chain(BRAND_KEYS) {
            let mut palette = TOKYO_NIGHT;
            (key.set)(&mut palette, Rgb(0x123456));
            assert_eq!((key.get)(&palette), Rgb(0x123456), "{}", key.name);
        }
    }

    #[test]
    fn old_files_resolve_without_follow_system() {
        let s = resolve(r##"{ "extends": "dracula" }"##);
        assert!(!s.follow_system);
        assert_eq!(s.light_theme, Preset::ClassicLight);
        assert_eq!(s.dark_theme, Preset::ClassicDark);
        let file = s.to_file();
        assert!(
            file.follow_system.is_none() && file.light_theme.is_none() && file.dark_theme.is_none()
        );
    }

    #[test]
    fn follow_system_round_trips() {
        let s = resolve(
            r##"{ "extends": "dracula", "follow_system": true,
                "light_theme": "github-light", "dark_theme": "nord" }"##,
        );
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        let again = ThemeSettings::resolve(&s.to_file());
        assert!(again.follow_system);
        assert_eq!(
            (again.light_theme, again.dark_theme),
            (Preset::GitHubLight, Preset::Nord)
        );
        assert_eq!(again.preset, Preset::Dracula);
    }

    #[test]
    fn wrong_kind_of_theme_falls_back() {
        let s = resolve(r##"{ "light_theme": "dracula", "dark_theme": "nope" }"##);
        assert_eq!(
            (s.light_theme, s.dark_theme),
            (Preset::ClassicLight, Preset::ClassicDark)
        );
        assert_eq!(s.problems.len(), 2, "{:?}", s.problems);
    }

    #[test]
    fn effective_picks_by_appearance() {
        let s = resolve(
            r##"{ "extends": "dracula", "follow_system": true,
                "light_theme": "github-light", "dark_theme": "nord" }"##,
        );
        assert_eq!(s.effective(false).preset, Preset::GitHubLight);
        assert_eq!(s.effective(true).preset, Preset::Nord);
        assert_eq!(s.effective(true).palette, Preset::Nord.palette());
        let off = resolve(r##"{ "extends": "dracula" }"##);
        assert_eq!(off.effective(false).preset, Preset::Dracula);
    }

    #[test]
    fn effective_ignores_manual_overrides() {
        let s = resolve(
            r##"{ "extends": "tokyo-night", "colors": { "scrim": "#101010" },
                "follow_system": true, "dark_theme": "nord" }"##,
        );
        assert_eq!(s.effective(true).palette, Preset::Nord.palette());
    }

    #[test]
    fn choosing_a_preset_stops_following_the_system() {
        let mut s = ThemeSettings {
            follow_system: true,
            ..ThemeSettings::default()
        };
        s.choose_preset(Preset::Dracula);
        assert!(!s.follow_system);
        assert_eq!(s.preset, Preset::Dracula);
        assert_eq!(s.effective(false).preset, Preset::Dracula);
    }

    #[test]
    fn effective_carries_classic_accent() {
        let mut s = ThemeSettings {
            follow_system: true,
            ..ThemeSettings::default()
        };
        Accent::Violet.apply(&mut s.palette, s.preset.is_dark());
        let light = s.effective(false);
        assert_eq!(light.preset, Preset::ClassicLight);
        assert_eq!(Accent::of(&light.palette, false), Some(Accent::Violet));
        let dark = s.effective(true);
        assert_eq!(dark.preset, Preset::ClassicDark);
        assert_eq!(Accent::of(&dark.palette, true), Some(Accent::Violet));
    }

    #[test]
    fn the_system_accent_is_followed_and_never_saved_as_a_colour() {
        let mut s = ThemeSettings::default();
        s.choose_accent(Accent::Violet);
        s.choose_accent(Accent::System(Rgb(0x0078d4)));
        let file = s.to_file();
        assert_eq!(file.colors.len(), 1, "{:?}", file.colors);
        assert_eq!(file.colors["primary"], SYSTEM_ACCENT);
        assert!(file.brand.is_empty(), "{:?}", file.brand);

        let again = ThemeSettings::resolve(&file);
        assert!(again.problems.is_empty(), "{:?}", again.problems);
        assert!(again.follow_accent);
        // The computer's colour moves, and the same settings draw the new one.
        for colour in [0x0078d4, 0xe81123].map(Rgb) {
            let mut expected = CLASSIC_DARK;
            Accent::System(colour).apply(&mut expected, true);
            assert_eq!(again.drawn(true, Some(colour)).palette, expected);
        }
        assert_eq!(again.drawn(true, None).palette, CLASSIC_DARK);

        s.choose_accent(Accent::Coral);
        assert!(!s.follow_accent);
        assert_eq!(Accent::of(&s.palette, true), Some(Accent::Coral));
    }

    #[test]
    fn the_system_accent_follows_onto_classic_slots_only() {
        let colour = Rgb(0xffb900);
        let mut s = resolve(
            r##"{ "colors": { "primary": "system" }, "follow_system": true,
                "dark_theme": "nord" }"##,
        );
        let mut light = Preset::ClassicLight.palette();
        Accent::System(colour).apply(&mut light, false);
        assert_eq!(s.drawn(false, Some(colour)).palette, light);
        assert_eq!(s.drawn(true, Some(colour)).palette, Preset::Nord.palette());

        s.choose_preset(Preset::Dracula);
        assert!(!s.follow_accent);
        let refused = resolve(r##"{ "extends": "dracula", "colors": { "primary": "system" } }"##);
        assert!(!refused.follow_accent);
        assert_eq!(refused.palette, Preset::Dracula.palette());
        assert_eq!(refused.problems.len(), 1);
    }

    #[test]
    fn colours_written_beside_the_system_accent_are_kept() {
        let s = resolve(
            r##"{ "colors": { "primary": "system", "danger": "#ff0000" },
                "brand": { "message_sent": "#123456" } }"##,
        );
        let drawn = s.drawn(true, Some(Rgb(0x0078d4))).palette;
        assert_eq!(drawn.message_sent, Rgb(0x123456));
        assert_eq!(drawn.danger, Rgb(0xff0000));
        assert_ne!(drawn.primary, CLASSIC_DARK.primary);
    }

    /// What a build from before the system accent does with the same value.
    #[test]
    fn an_accent_value_nobody_knows_costs_one_colour() {
        let s = resolve(r##"{ "font_size": 18, "colors": { "primary": "someday" } }"##);
        assert_eq!(s.palette, CLASSIC_DARK);
        assert_eq!(s.font_size, 18.0);
        assert_eq!(s.problems.len(), 1);
    }

    #[test]
    fn every_preset_can_fill_its_follow_system_slot() {
        for preset in Preset::ALL.into_iter().filter(|p| !p.is_winter()) {
            let key = if preset.is_dark() {
                "dark_theme"
            } else {
                "light_theme"
            };
            // A non-Classic manual theme, so a Classic slot is the preset's
            // own palette rather than one wearing the carried accent.
            let s = resolve(&format!(
                r##"{{ "extends": "dracula", "follow_system": true, "{key}": "{}" }}"##,
                preset.id()
            ));
            assert!(s.problems.is_empty(), "{}: {:?}", preset.id(), s.problems);
            if preset.is_dark() {
                assert_eq!(s.dark_theme, preset);
                assert_eq!(s.effective(true).preset, preset);
                assert_eq!(s.effective(true).palette, preset.palette());
            } else {
                assert_eq!(s.light_theme, preset);
                assert_eq!(s.effective(false).preset, preset);
                assert_eq!(s.effective(false).palette, preset.palette());
            }
            assert_eq!(s.preset, Preset::Dracula);
            assert!(s.follow_system);
        }
    }

    #[test]
    fn doodle_wallpapers_and_their_size_round_trip() {
        use crate::theme::wallpaper::Wallpaper;
        let settings = resolve(r#"{ "wallpaper": "felt-tip", "doodle_size": "large" }"#);
        assert!(settings.problems.is_empty(), "{:?}", settings.problems);
        assert_eq!(settings.wallpaper, Wallpaper::FeltTip);
        assert_eq!(settings.doodle_size, DoodleSize::Large);
        let again = parse(&preview(&settings));
        assert_eq!(again.wallpaper, settings.wallpaper);
        assert_eq!(again.doodle_size, settings.doodle_size);
    }

    /// A file from before the doodles must save back without a key that an
    /// older Velo would refuse, and a bad value costs only itself.
    #[test]
    fn doodle_size_is_absent_by_default_and_falls_back_alone() {
        let old = resolve(r#"{ "wallpaper": "ocean" }"#);
        assert_eq!(old.doodle_size, DoodleSize::Medium);
        assert!(!preview(&old).contains("doodle_size"));

        let odd = resolve(r#"{ "wallpaper": "ballpoint", "doodle_size": "huge" }"#);
        assert_eq!(odd.doodle_size, DoodleSize::Medium);
        assert_eq!(odd.wallpaper.id(), "ballpoint");
        assert_eq!(odd.problems.len(), 1);

        let unknown = resolve(r#"{ "wallpaper": "crayon", "doodle_size": "small" }"#);
        assert_eq!(unknown.wallpaper, Default::default());
        assert_eq!(unknown.doodle_size, DoodleSize::Small);
        assert_eq!(unknown.problems.len(), 1);
    }

    #[test]
    fn follow_system_keeps_wallpaper_and_manual_choice() {
        let s = resolve(
            r##"{ "extends": "classic-light", "wallpaper": "ocean",
                "follow_system": true, "light_theme": "github-light",
                "dark_theme": "nord" }"##,
        );
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        let drawn = s.effective(true);
        assert_eq!(drawn.preset, Preset::Nord);
        assert_eq!(drawn.wallpaper, s.wallpaper);
        assert_eq!(s.preset, Preset::ClassicLight);
        let file = s.to_file();
        assert_eq!(file.extends.as_deref(), Some("classic-light"));
        assert_eq!(file.wallpaper.as_deref(), Some("ocean"));
        assert_eq!(file.follow_system, Some(true));
    }

    #[test]
    fn winter_is_worn_in_its_season_and_leaves_the_theme_before_it() {
        let raw = r##"{ "extends": "nord", "colors": { "danger": "#ff0000" },
            "follow_system": true, "light_theme": "github-light", "winter": "dark" }"##;
        let file: ThemeFile = serde_json::from_str(raw).unwrap();
        let on = ThemeSettings::resolve_in(&file, true);
        assert!(on.problems.is_empty(), "{:?}", on.problems);
        let drawn = on.effective_in(false, true);
        assert_eq!(drawn.preset, Preset::WinterDark);
        assert_eq!(drawn.palette, Preset::WinterDark.palette());
        // Midnight, with the window open: the theme from before, all of it.
        assert_eq!(on.effective_in(false, false).preset, Preset::GitHubLight);
        assert_eq!(
            (on.preset, on.palette.danger),
            (Preset::Nord, Rgb(0xff0000))
        );
        let saved = on.to_file();
        assert_eq!(saved.extends.as_deref(), Some("nord"));
        assert_eq!(saved.winter.as_deref(), Some("dark"));
        assert_eq!(saved.follow_system, Some(true));
        // Read again after it: nothing to report, and nothing kept.
        let off = ThemeSettings::resolve_in(&saved, false);
        assert!(off.problems.is_empty(), "{:?}", off.problems);
        assert_eq!((off.preset, off.winter), (Preset::Nord, None));
        assert_eq!(off.to_file().winter, None);
    }

    #[test]
    fn choosing_winter_and_another_theme_after_it() {
        let mut settings = ThemeSettings::default();
        settings.choose_preset(Preset::Nord);
        settings.choose_preset(Preset::WinterLight);
        settings.remember_preset();
        assert_eq!(settings.preset, Preset::Nord);
        assert_eq!(settings.worn_in(true), Some(Preset::WinterLight));
        assert_eq!(settings.worn_in(false), None);
        assert_eq!(settings.recent.first(), Some(&Preset::WinterLight));
        settings.choose_preset(Preset::Dracula);
        assert_eq!(settings.worn_in(true), None);
        assert_eq!(settings.effective_in(true, true).preset, Preset::Dracula);
    }

    #[test]
    fn an_odd_winter_costs_nothing_else() {
        let file = |raw| serde_json::from_str::<ThemeFile>(raw).unwrap();
        let odd = ThemeSettings::resolve_in(&file(r#"{"extends":"nord","winter":"icy"}"#), true);
        assert_eq!((odd.preset, odd.winter), (Preset::Nord, None));
        assert_eq!(odd.problems.len(), 1);
        let by_hand = file(r#"{"extends":"winter-light","dark_theme":"winter-dark"}"#);
        let by_hand = ThemeSettings::resolve_in(&by_hand, true);
        assert_eq!(by_hand.preset, Preset::default());
        assert_eq!(by_hand.worn_in(true), Some(Preset::WinterLight));
        assert_eq!(by_hand.dark_theme, DEFAULT_DARK_THEME);
    }
}
