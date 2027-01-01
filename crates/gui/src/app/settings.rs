//! Settings screen state.
//!
//! Settings is a screen rather than a dialog: theme editing is exploratory,
//! and a modal that has to be dismissed to see what it did to the window is
//! the wrong shape for it. It opens over the conversation view and Escape
//! closes it.

use gpui::{App, AppContext as _, Context, WeakEntity, Window};

use velo_core::LogLevel;

use crate::app::WhatsAppApp;
use crate::app::notices::Tone;
use crate::session::StorageUsage;
use crate::theme::{ActiveProductTheme as _, ThemeSettings, config};
use log::{error, info};

/// A destination in the settings nav.
///
/// Named for the object each one is about, not for the fact that they are
/// settings — the surrounding screen already says that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsSection {
    #[default]
    General,
    Account,
    Appearance,
    Chats,
    Notifications,
    AudioVideo,
    Language,
    Storage,
    Privacy,
    Shortcuts,
    /// Experiments, with Plugins reached from inside.
    Labs,
    Updates,
    News,
    About,
    Plugins,
    /// Logs and the theme file, reached from About.
    Advanced,
}

impl SettingsSection {
    /// The sections the side nav lists, in the groups it draws them in.
    /// Plugins is reached from Velo Labs and Advanced from About.
    pub const GROUPS: [&'static [Self]; 3] = [
        &[
            Self::General,
            Self::Account,
            Self::Appearance,
            Self::Language,
        ],
        &[
            Self::Chats,
            Self::Notifications,
            Self::AudioVideo,
            Self::Storage,
            Self::Privacy,
            Self::Shortcuts,
        ],
        &[Self::Labs, Self::Updates, Self::News, Self::About],
    ];

    /// Every section there is a way to, in the order they are listed.
    pub fn all() -> impl Iterator<Item = Self> {
        Self::GROUPS
            .into_iter()
            .flatten()
            .copied()
            .filter(|section| section.offered())
    }

    /// Whether this build has anything to show there. A page is updated by
    /// its server.
    pub fn offered(self) -> bool {
        match self {
            Self::Updates | Self::News => !cfg!(target_family = "wasm"),
            _ => true,
        }
    }

    /// The page this one is reached from, when it is not in the side nav.
    pub fn parent(self) -> Option<Self> {
        match self {
            Self::Plugins => Some(Self::Labs),
            Self::Advanced => Some(Self::About),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::General => crate::tr!(SettingsGeneral),
            Self::Account => crate::tr!(Accounts),
            Self::Appearance => crate::tr!(Appearance),
            Self::Chats => crate::tr!(SettingsChats),
            Self::Notifications => crate::tr!(SettingsNotifications),
            Self::AudioVideo => crate::tr!(SettingsVoiceVideo),
            Self::Language => crate::tr!(SettingsLanguage),
            Self::Storage => crate::tr!(SettingsStorage),
            Self::Privacy => crate::tr!(SettingsPrivacy),
            Self::Shortcuts => crate::tr!(SettingsShortcuts),
            Self::Labs => "Velo Labs",
            Self::Updates => crate::tr!(SettingsUpdates),
            Self::News => crate::tr!(SettingsNews),
            Self::About => crate::tr!(SettingsAbout),
            Self::Plugins => crate::tr!(PluginsText),
            Self::Advanced => crate::tr!(SettingsTroubleshooting),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Account => "account",
            Self::Appearance => "appearance",
            Self::Chats => "chats",
            Self::Notifications => "notifications",
            Self::AudioVideo => "audio-video",
            Self::Language => "language",
            Self::Storage => "storage",
            Self::Privacy => "privacy",
            Self::Shortcuts => "shortcuts",
            Self::Labs => "labs",
            Self::Updates => "updates",
            Self::News => "news",
            Self::About => "about",
            Self::Plugins => "plugins",
            Self::Advanced => "advanced",
        }
    }
}

/// What the Settings screen is showing and editing.
pub struct SettingsState {
    pub section: SettingsSection,
    /// How far down the page is scrolled. Each section starts at its top.
    pub scroll: gpui::ScrollHandle,
    /// The theme as it would be saved. Edited live so the window shows the
    /// result while it is being chosen, which is the only honest way to pick
    /// a colour.
    pub draft: ThemeSettings,
    /// The theme in force when Settings opened, so `Revert` has something to
    /// go back to without re-reading the file.
    pub original: ThemeSettings,
}

impl SettingsState {
    fn save_theme(&mut self, write: impl FnOnce(&ThemeSettings) -> Result<String, String>) {
        self.save_choice(
            |saved, draft| {
                saved.preset = draft.preset;
                saved.palette = draft.palette;
                saved.follow_accent = draft.follow_accent;
                saved.follow_system = draft.follow_system;
                saved.winter = draft.winter;
            },
            write,
        );
    }

    // Persist just the clicked appearance choice. Revert must still undo
    // unrelated edits, and a failed write must leave a retryable draft.
    fn save_choice(
        &mut self,
        change: impl FnOnce(&mut ThemeSettings, &ThemeSettings),
        write: impl FnOnce(&ThemeSettings) -> Result<String, String>,
    ) {
        let mut saved = self.original.clone();
        change(&mut saved, &self.draft);
        if (saved.preset, saved.winter) != (self.original.preset, self.original.winter) {
            saved.remember_preset();
        }
        match write(&saved) {
            Ok(_) => {
                saved.problems.clear();
                self.draft.problems.clear();
                self.draft.recent.clone_from(&saved.recent);
                self.original = saved;
            }
            Err(err) => self.draft.problems = vec![crate::tr!(save_failed, err)],
        }
    }

    pub fn new(current: ThemeSettings) -> Self {
        Self {
            section: SettingsSection::default(),
            scroll: gpui::ScrollHandle::new(),
            draft: current.clone(),
            original: current,
        }
    }

    /// Whether the draft departs from what was in force on open.
    pub fn is_dirty(&self) -> bool {
        self.draft.favourites != self.original.favourites
            || self.draft.palette != self.original.palette
            || self.draft.follow_accent != self.original.follow_accent
            || self.draft.preset != self.original.preset
            || self.draft.density != self.original.density
            || self.draft.font_size != self.original.font_size
            || self.draft.message_scale != self.original.message_scale
            || self.draft.language != self.original.language
            || self.draft.language_auto != self.original.language_auto
            || self.draft.wallpaper != self.original.wallpaper
            || self.draft.doodle_size != self.original.doodle_size
            || self.draft.quick_reactions != self.original.quick_reactions
            || self.draft.motion != self.original.motion
            || self.draft.reduce_transparency != self.original.reduce_transparency
            || self.draft.window_material != self.original.window_material
            || self.draft.see_through != self.original.see_through
            || self.draft.follow_system != self.original.follow_system
            || self.draft.light_theme != self.original.light_theme
            || self.draft.dark_theme != self.original.dark_theme
            || self.draft.winter != self.original.winter
    }

    /// Where the theme document is kept, for the pane that names it.
    pub fn config_location(&self) -> Option<String> {
        config::config_location()
    }

    /// What Save would write, as text.
    ///
    /// The pane named the file and stopped there, which left no way to see
    /// what a preset actually *is* — or to check what an edit did — without
    /// leaving the app to open the file. This is the same serialization the
    /// writer uses, so what is shown is what would land.
    pub fn draft_json(&self) -> String {
        config::preview(&self.draft)
    }
}

/// The Settings screen, and the answers it is the only thing that shows.
///
/// An entity because Settings is a screen: while it is up the conversation
/// view is not, and everything here — the theme being edited, the totals, the
/// log level somebody chose — is about that screen and nothing else. Its
/// methods take a `Context<Settings>`, so editing a palette cannot mark a
/// conversation as having moved.
///
/// What stays on the window is everything that has to *ask* the daemon: it
/// owns both the store and the media cache, so it is the only process that
/// can measure either, and the session is the window's.
pub(super) struct Settings {
    /// The screen, when it is open. `None` is the conversation view.
    open: Option<SettingsState>,
    /// What this account occupies on disk, as the daemon last measured it.
    storage: Option<StorageUsage>,
    /// The log level somebody chose in this front end, if they chose one.
    ///
    /// Kept so a reconnection can say it again: an ask made while the daemon
    /// was unreachable reached nobody, and one made before it restarted is
    /// one it may not have read. `None` is nobody having asked, which is not
    /// the same as `info` and must not be sent as one — a fresh window at the
    /// default must not quiet a daemon another window put at `debug`.
    ///
    /// It starts from the store where the store is this front end's own — a
    /// page's `localStorage`, which no daemon can open, so a choice made
    /// there is one only this side can carry across a reload. It does not on
    /// a desktop, where the stored answer is the daemon's own file and the
    /// daemon read it before this window existed.
    ///
    /// And never where this run was given a level from outside. `?log=` wins
    /// over the stored choice for the run it was given for, which is the
    /// whole of the precedence — so seeding from the store there would send
    /// the stored level at the first connection and, in the tab holding the
    /// account, hand it to a daemon sharing this process's own logging
    /// state: `?log=off` beside a stored `debug` would turn itself back on.
    log_level_asked: Option<LogLevel>,
    /// Which account the answers still in flight belong to.
    ///
    /// A measurement asked of one daemon can land after the window has been
    /// handed to another, and this screen survives the change — so the answer
    /// has to say whose it is. Bumped by [`Self::forget`]; an answer whose
    /// epoch no longer matches is dropped rather than displayed.
    account_epoch: usize,
    pub(super) devices: super::call_devices::DeviceUi,
    pub(super) call_devices: velo_core::CallDevicePreferences,
}

impl Settings {
    pub(super) fn new() -> Self {
        Self {
            open: None,
            storage: None,
            log_level_asked: (crate::platform::log_store::is_ours()
                && velo_logging::forced().is_none())
            .then(velo_logging::stored)
            .flatten(),
            account_epoch: 0,
            call_devices: Default::default(),
            devices: Default::default(),
        }
    }

    pub(super) fn state(&self) -> Option<&SettingsState> {
        self.open.as_ref()
    }

    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub(super) fn show(&mut self, state: SettingsState, cx: &mut Context<Self>) {
        self.open = Some(state);
        cx.notify();
    }

    pub(super) fn close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.open.take().is_some() {
            self.devices.cancel_prepared_call();
            cx.notify();
            return true;
        }
        false
    }

    /// Move to another pane, and say which one it landed on.
    ///
    /// `None` when nothing moved — either there is no screen, or it was
    /// already there. The answer is what decides whether anything is
    /// re-measured, and asking again for a click that changed nothing is two
    /// directory reads in another process for no reason.
    pub(super) fn set_section(
        &mut self,
        section: SettingsSection,
        cx: &mut Context<Self>,
    ) -> Option<SettingsSection> {
        let open = self.open.as_mut()?;
        if open.section == section {
            return None;
        }
        open.section = section;
        open.scroll = gpui::ScrollHandle::new();
        cx.notify();
        Some(section)
    }

    /// What the store and the media cache occupy, as last measured.
    pub(super) fn storage(&self) -> Option<StorageUsage> {
        self.storage
    }

    /// Which account a measurement in flight has to still belong to.
    pub(super) fn epoch(&self) -> usize {
        self.account_epoch
    }

    /// Take a measurement, unless it is the previous account's.
    ///
    /// Settings stays open across a re-pair, and the old account's totals
    /// landing under the new one is a number that is simply untrue.
    pub(super) fn measured(&mut self, usage: StorageUsage, epoch: usize, cx: &mut Context<Self>) {
        if self.take_measurement(usage, epoch) {
            cx.notify();
        }
    }

    /// The half of [`Self::measured`] with the decision in it: whether this
    /// answer is about the account on screen, and therefore whether it is
    /// shown at all.
    fn take_measurement(&mut self, usage: StorageUsage, epoch: usize) -> bool {
        if self.account_epoch != epoch {
            return false;
        }
        self.storage = Some(usage);
        true
    }

    pub(super) fn log_level_asked(&self) -> Option<LogLevel> {
        self.log_level_asked
    }

    pub(super) fn remember_log_level(&mut self, level: LogLevel) {
        self.log_level_asked = Some(level);
    }

    /// What the *old* account occupied, and the query that is still measuring
    /// it.
    ///
    /// Settings survives the reset, so a completion landing after it would
    /// show the previous account's database and media under the new one; the
    /// epoch is what the detached task checks.
    pub(super) fn forget(&mut self, cx: &mut Context<Self>) {
        self.depart();
        cx.notify();
    }

    /// The half of [`Self::forget`] with no window in it. The epoch bump is
    /// the disowning: a measurement already in flight cannot be stopped, so
    /// it asks on the way back whether the account it was asked for is still
    /// the one on screen.
    fn depart(&mut self) {
        self.storage = None;
        self.devices.depart();
        self.account_epoch = self.account_epoch.wrapping_add(1);
    }

    /// Put an open Settings screen back in step with a theme file that
    /// changed underneath it.
    ///
    /// The pane holds two copies — the draft it is editing and the state it
    /// would revert to — and the heartbeat installs an external edit into the
    /// global without either of them hearing about it. The controls then
    /// describe a palette the window is not showing, and the next density or
    /// preset click writes that whole stale palette back over the edit.
    ///
    /// A clean draft is nobody's work, so it adopts the file. A dirty one is
    /// somebody's, in progress, and is re-applied instead: the person
    /// choosing a colour right now outranks a background write, and the two
    /// agreeing again is what matters either way.
    pub(super) fn adopt_reloaded_theme(&mut self, cx: &mut Context<Self>) {
        let Some(settings) = &mut self.open else {
            return;
        };
        let loaded = cx.product().settings();
        if settings.is_dirty() {
            let draft = settings.draft.clone();
            crate::theme::install(draft, cx);
            return;
        }
        settings.draft = loaded.clone();
        settings.original = loaded;
        cx.notify();
    }

    pub(super) fn toggle_favourite(
        &mut self,
        preset: crate::theme::Preset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            let favourites = &mut settings.draft.favourites;
            if let Some(index) = favourites.iter().position(|p| *p == preset) {
                favourites.remove(index);
            } else {
                favourites.push(preset);
            }
            settings.save_choice(
                |saved, draft| saved.favourites.clone_from(&draft.favourites),
                crate::theme::config::save,
            );
            self.apply_draft(window, cx);
        }
    }

    /// Switch preset, taking its palette wholesale.
    ///
    /// Picking a preset means wanting that preset, so any per-key overrides
    /// go with it — keeping them would make the card lie about what is
    /// selected.
    pub(super) fn set_preset(
        &mut self,
        preset: crate::theme::Preset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::theme::accent::Accent;
        if preset.is_winter() {
            // Over the theme that is there, which keeps its accent.
            if let Some(settings) = &mut self.open {
                settings.draft.choose_preset(preset);
                settings.save_theme(crate::theme::config::save);
            }
            self.apply_draft(window, cx);
            crate::winter::show(cx);
            return;
        }
        if let Some(settings) = &mut self.open {
            // Between the two Classic presets the accent travels with the
            // switch: someone who chose violet wants violet in the light
            // theme too. Other presets carry an accent of their own.
            let follow_accent = settings.draft.follow_accent;
            let carried = (is_classic(settings.draft.preset) && !follow_accent)
                .then(|| Accent::of(&settings.draft.palette, settings.draft.preset.is_dark()))
                .flatten();
            settings.draft.choose_preset(preset);
            settings.draft.follow_accent = follow_accent && is_classic(preset);
            if let Some(accent) = carried.filter(|_| is_classic(preset)) {
                accent.apply(&mut settings.draft.palette, preset.is_dark());
            }
            settings.save_theme(crate::theme::config::save);
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_accent(
        &mut self,
        accent: crate::theme::accent::Accent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            settings.draft.choose_accent(accent);
            settings.save_theme(crate::theme::config::save);
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_language(
        &mut self,
        choice: Option<crate::i18n::Language>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            settings.draft.language = choice.unwrap_or_else(crate::i18n::Language::of_system);
            settings.draft.language_auto = choice.is_none();
            settings.save_choice(
                |saved, draft| {
                    saved.language = draft.language;
                    saved.language_auto = draft.language_auto;
                },
                crate::theme::config::save,
            );
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_density(
        &mut self,
        density: crate::theme::metrics::Density,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            settings.draft.density = density;
            settings.save_choice(
                |saved, draft| saved.density = draft.density,
                crate::theme::config::save,
            );
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_reduce_transparency(
        &mut self,
        reduce: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            settings.draft.reduce_transparency = reduce;
            settings.save_choice(
                |saved, draft| saved.reduce_transparency = draft.reduce_transparency,
                crate::theme::config::save,
            );
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_window_material(
        &mut self,
        material: crate::theme::window_material::WindowMaterial,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            settings.draft.window_material = material;
            settings.save_choice(
                |saved, draft| saved.window_material = draft.window_material,
                crate::theme::config::save,
            );
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_see_through(
        &mut self,
        reach: crate::theme::window_material::SeeThrough,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            settings.draft.see_through = reach;
            settings.save_choice(
                |saved, draft| saved.see_through = draft.see_through,
                crate::theme::config::save,
            );
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_follow_system(
        &mut self,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            settings.draft.follow_system = on;
            settings.draft.winter = None;
            settings.save_choice(
                |saved, draft| {
                    saved.follow_system = draft.follow_system;
                    saved.winter = draft.winter;
                },
                crate::theme::config::save,
            );
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_light_theme(
        &mut self,
        preset: crate::theme::Preset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            settings.draft.light_theme = preset;
            settings.save_choice(
                |saved, draft| saved.light_theme = draft.light_theme,
                crate::theme::config::save,
            );
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_dark_theme(
        &mut self,
        preset: crate::theme::Preset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            settings.draft.dark_theme = preset;
            settings.save_choice(
                |saved, draft| saved.dark_theme = draft.dark_theme,
                crate::theme::config::save,
            );
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_motion(
        &mut self,
        motion: crate::motion::MotionLevel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            settings.draft.motion = motion;
            settings.save_choice(
                |saved, draft| saved.motion = draft.motion,
                crate::theme::config::save,
            );
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_wallpaper(
        &mut self,
        wallpaper: crate::theme::wallpaper::Wallpaper,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            settings.draft.wallpaper = wallpaper;
            settings.save_choice(
                |saved, draft| saved.wallpaper = draft.wallpaper,
                crate::theme::config::save,
            );
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_doodle_size(
        &mut self,
        size: crate::theme::doodle::DoodleSize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            settings.draft.doodle_size = size;
            settings.save_choice(
                |saved, draft| saved.doodle_size = draft.doodle_size,
                crate::theme::config::save,
            );
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn change_quick_reactions(
        &mut self,
        change: impl FnOnce(&mut Vec<&'static str>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &mut self.open {
            change(&mut settings.draft.quick_reactions);
            settings.save_choice(
                |saved, draft| saved.quick_reactions.clone_from(&draft.quick_reactions),
                crate::theme::config::save,
            );
        }
        self.apply_draft(window, cx);
    }

    pub(super) fn set_message_scale(
        &mut self,
        scale: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(settings) = &mut self.open else {
            return;
        };
        if settings.draft.message_scale == scale || !config::MESSAGE_SCALES.contains(&scale) {
            return;
        }
        settings.draft.message_scale = scale;
        settings.save_choice(
            |saved, draft| saved.message_scale = draft.message_scale,
            crate::theme::config::save,
        );
        self.apply_draft(window, cx);
    }

    /// Nudge the base font, which scales the whole interface.
    pub(super) fn step_font_size(
        &mut self,
        delta: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::theme::config::{MAX_FONT_SIZE, MIN_FONT_SIZE};
        let Some(settings) = &mut self.open else {
            return;
        };
        let next = (settings.draft.font_size + delta).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        if (next - settings.draft.font_size).abs() < f32::EPSILON {
            return;
        }
        settings.draft.font_size = next;
        settings.save_choice(
            |saved, draft| saved.font_size = draft.font_size,
            crate::theme::config::save,
        );
        self.apply_draft(window, cx);
    }

    /// Install the draft theme so the window shows the change while it is
    /// being chosen.
    pub(super) fn apply_draft(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = &self.open else {
            return;
        };
        let draft = settings.draft.clone();
        crate::theme::install(draft, cx);
        // The base font is the rem reference, so frames already laid out
        // against the old one are stale. Refresh every window: the tokens
        // are global, and a second window would otherwise keep the previous
        // palette until something else painted it.
        cx.refresh_windows();
        cx.notify();
    }

    /// Put back the theme that was in force when Settings opened.
    pub(super) fn revert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = &mut self.open else {
            return;
        };
        settings.draft = settings.original.clone();
        self.apply_draft(window, cx);
    }

    /// Write the draft to `theme.json`.
    ///
    /// Reports the outcome in Settings rather than only to the log: a save
    /// that failed silently is indistinguishable from one that worked.
    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        let Some(settings) = &mut self.open else {
            return;
        };
        let mut saved = settings.draft.clone();
        if saved.preset != settings.original.preset {
            saved.remember_preset();
        }
        match crate::theme::config::save(&saved) {
            Ok(location) => {
                info!("Wrote theme to {location}");
                // Cleared *before* the copy, or `original` keeps the warnings
                // the save just made untrue: reverting in the same session, or
                // closing and reopening Settings, resurrected complaints about
                // a file that is now valid.
                saved.problems.clear();
                crate::theme::install(saved.clone(), cx);
                settings.draft = saved;
                settings.original = settings.draft.clone();
            }
            Err(err) => {
                error!("Could not save the theme: {err}");
                settings.draft.problems = vec![crate::tr!(save_failed, err)];
            }
        }
        cx.notify();
    }

    /// Re-read `theme.json` from disk, discarding the draft.
    pub(super) fn reload(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let loaded = crate::theme::config::load();
        crate::theme::install(loaded.clone(), cx);
        if let Some(settings) = &mut self.open {
            settings.draft = loaded.clone();
            settings.original = loaded;
        }
        cx.refresh_windows();
        cx.notify();
    }
}

impl WhatsAppApp {
    /// Ask where to put the problem report and write it there.
    pub(crate) fn save_report_as(&mut self, report: String, cx: &mut Context<Self>) {
        let Some(folder) = crate::platform::download::save_as_directory() else {
            return;
        };
        let chosen = cx.prompt_for_new_path(&folder, Some("velo-report.txt"));
        cx.spawn(async move |entity, cx| {
            let Ok(Ok(Some(target))) = chosen.await else {
                return;
            };
            let written = cx
                .background_spawn(async move { std::fs::write(target, report) })
                .await;
            if let Err(error) = written {
                let _ = entity.update(cx, |app, cx| {
                    app.report_desktop_setting_error(error.to_string(), cx);
                });
            }
        })
        .detach();
    }

    pub(crate) fn report_desktop_setting_error(&mut self, error: String, cx: &mut Context<Self>) {
        self.notify_user(error, super::notices::Tone::Problem, cx);
    }

    /// The Settings screen, when it is open.
    pub fn settings<'a>(&self, cx: &'a App) -> Option<&'a SettingsState> {
        self.settings.read(cx).state()
    }

    /// Whether a Settings screen is up, for `sync_overlay_focus` and for the
    /// render pass that draws it in place of the conversation.
    pub(super) fn showing_settings(&self, cx: &App) -> bool {
        self.settings.read(cx).is_open()
    }

    /// Put an open Settings screen back in step with a theme file that
    /// changed underneath it. See [`Settings::adopt_reloaded_theme`].
    pub(super) fn adopt_reloaded_theme(&mut self, cx: &mut gpui::App) {
        self.settings
            .update(cx, |settings, cx| settings.adopt_reloaded_theme(cx));
    }

    /// What the store and the media cache occupy, as last measured.
    pub fn storage_usage(&self, cx: &App) -> Option<StorageUsage> {
        self.settings.read(cx).storage()
    }

    /// Ask the daemon to measure again.
    ///
    /// The daemon owns both paths, so it is the only process that can answer;
    /// this side holds the last answer and shows it while a new one is on the
    /// way, because a number that blanks every time the pane opens reads as a
    /// failure.
    pub fn refresh_storage_usage(&mut self, cx: &mut Context<Self>) {
        let Some(client) = &self.client else {
            return;
        };
        let waiting = client.storage_usage();
        #[cfg(target_family = "wasm")]
        let account = client.account();
        // Which account asked. The task is detached and the daemon it asked
        // can be replaced while it is still measuring, so the answer has to
        // say whose it is: Settings stays open across a re-pair, and the old
        // account's totals landing under the new one is a number that is
        // simply untrue.
        let settings = self.settings.clone();
        let epoch = settings.read(cx).epoch();
        cx.spawn(async move |_: WeakEntity<Self>, cx| {
            #[cfg_attr(not(target_family = "wasm"), allow(unused_mut))]
            let Ok(mut usage) = waiting.await else {
                return;
            };
            #[cfg(target_family = "wasm")]
            {
                let (avatar_bytes, avatar_files) =
                    crate::session::avatar::avatar_cache_usage(account).await;
                usage.media_bytes = usage.media_bytes.saturating_add(avatar_bytes);
                usage.media_files = usage.media_files.saturating_add(avatar_files);
            }
            settings.update(cx, |settings, cx| settings.measured(usage, epoch, cx));
        })
        .detach();
    }

    /// Change how much is logged, here and in the daemon, now and next time.
    ///
    /// Three things, and each is a different process or a different day.
    /// This window applies it to itself immediately — a front end writes its
    /// own share of the log, and a page attached to no daemon writes all of
    /// it. The daemon is told, because it holds the session and so writes
    /// nearly everything worth reading. And the choice is written down by
    /// whoever keeps a store of their own: the daemon's file on a desktop,
    /// which both processes read, and additionally the page's own browser
    /// store, which no daemon can reach.
    ///
    /// A store that will not take it is a notice rather than a refusal: the
    /// level *has* changed, and what failed is only the memory of it.
    pub fn set_log_level(&mut self, level: LogLevel, cx: &mut Context<Self>) {
        // This process, first and synchronously: it is one atomic store and
        // the point of the control.
        velo_logging::apply(level);
        // Remembered as the window's own ask, so a reconnection can say it
        // again. Not to have the window impose its level on every daemon it
        // reaches — a fresh window at `info` must not quiet a daemon somebody
        // else put at `debug` — but a level chosen while the daemon was
        // unreachable, or chosen at all, is one the daemon never heard.
        self.settings
            .update(cx, |settings, _| settings.remember_log_level(level));
        // The log level is the process's, not an account's, so it is asked
        // for on the control connection.
        let told_the_daemon = self.control().map(|client| client.set_log_level(level));

        // And written down by whoever keeps a store of their own. See
        // `platform::log_store`, which answers both halves of that: which
        // store, and on which thread — the desktop write is a file flushed
        // and renamed and belongs off the one that draws, and a page's is
        // `localStorage`, which exists on the window global and on no worker.
        //
        // Where the store is this front end's own, nothing is waited for:
        // no daemon writes it, and an answer that stalled — or a page
        // reloaded during the round trip — would take the choice with it.
        // Where it is not, the daemon writes the very file this window would
        // have, so the window writes nothing and two windows choosing at once
        // cannot leave the next start at the earlier answer. That is *waited
        // for* rather than assumed, because a frame handed to a full outbox
        // has been queued and not delivered: the daemon persists before it
        // acknowledges, so its answer is what makes "somebody remembered
        // this" true, and where it does not come this window is the only
        // thing left that can.
        let keeps_its_own = crate::platform::log_store::is_ours();
        let entity = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            if !keeps_its_own {
                let daemon_answered = match told_the_daemon {
                    Some(answer) => answer.await.is_ok(),
                    None => false,
                };
                if daemon_answered {
                    return;
                }
            }
            if let Err(e) = crate::platform::log_store::remember(cx).await {
                log::warn!("the log level was changed but not stored: {e}");
                let _ = entity.update(cx, |app, cx| {
                    app.notify_user(
                        crate::tr!(LoggingAtThatLevelNowButTheChoiceWillNotSurviveARestart),
                        Tone::Problem,
                        cx,
                    );
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Say the level again to a daemon this window has just reached.
    ///
    /// Only the level somebody chose *here*, and only if they chose one: the
    /// daemon reads the same stored answer this window does when it starts,
    /// so replaying an untouched default would be this window quieting a
    /// daemon another window had raised. What it covers is the ask that had
    /// nowhere to go — Settings used while the daemon was unreachable, and
    /// the daemon that restarted, or was never told, under a page whose own
    /// choice lives in a browser store no daemon can read.
    pub fn resend_log_level(&self, cx: &App) {
        let (Some(level), Some(client)) =
            (self.settings.read(cx).log_level_asked(), self.control())
        else {
            return;
        };
        // The answer is nobody's to wait for here: this is the window
        // repeating itself to a daemon it has just reached, and what it
        // wanted was for the level to arrive.
        let _answered = client.set_log_level(level);
    }

    /// Preferences saved for calls on this machine.
    pub fn call_device_preferences(&self, cx: &App) -> velo_core::CallDevicePreferences {
        self.settings.read(cx).call_devices.clone()
    }

    /// Delete the cached media and re-measure.
    ///
    /// In that order. The daemon wipes before it acknowledges, so measuring
    /// alongside the request read a size the files still had and the Storage
    /// pane went on showing the old total, which reads as a clear that did
    /// not work.
    pub fn clear_media_cache(&mut self, cx: &mut Context<Self>) {
        let Some(client) = &self.client else {
            return;
        };
        let account = client.account();
        let cleared = client.clear_media_cache();
        let entity = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            // A refusal drops the sender, and the size on screen is then the
            // last honest one there was.
            if cleared.await.is_err() {
                return;
            }
            if let Err(error) = crate::session::avatar::clear_cache_storage(Some(account)).await {
                log::warn!("browser avatar cache clear failed: {error}");
                let _ = entity.update(cx, |app, cx| {
                    app.notify_user(
                        crate::tr!(
                            SomeCachedProfilePhotosCouldNotBeClearedFreeBrowserStorageAndTryAgain
                        ),
                        Tone::Problem,
                        cx,
                    );
                    app.refresh_storage_usage(cx);
                });
                return;
            }
            let _ = entity.update(cx, |app, cx| {
                app.avatar_manager.clear();
                app.auto_download_attempts.clear();
                app.last_avatar_window_fingerprint = None;
                crate::session::clear_image_sources();
                app.refresh_storage_usage(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

/// The presets the accent picker is offered for: the ones whose accent is
/// the messenger green, which the accents were measured against.
/// Whether Appearance offers the accent picker.
///
/// Accents live on the Classic presets. While following the system they still
/// belong to the manual Classic palette and travel onto a Classic slot, so the
/// picker stays available whenever the theme on screen is Classic and that
/// carry can happen. A non-Classic manual theme has nowhere to store an accent
/// without rewriting its own colours.
pub(crate) fn shows_accents(draft: &ThemeSettings, drawn: crate::theme::Preset) -> bool {
    is_classic(drawn) && (!draft.follow_system || is_classic(draft.preset))
}

/// The preset Appearance is drawing, which differs from the manual choice
/// while the system is being followed.
pub(crate) fn drawn_preset(draft: &ThemeSettings, system_dark: bool) -> crate::theme::Preset {
    draft.effective(system_dark).preset
}

pub(crate) fn is_classic(preset: crate::theme::Preset) -> bool {
    matches!(
        preset,
        crate::theme::Preset::ClassicDark | crate::theme::Preset::ClassicLight
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Preset;
    use crate::theme::metrics::Density;

    fn usage(bytes: u64) -> StorageUsage {
        StorageUsage {
            database_bytes: bytes,
            media_bytes: 0,
            media_files: 0,
        }
    }

    /// Settings survives a re-pair, and a measurement asked of the previous
    /// daemon can land after it. Shown under the new account, it is a number
    /// that is simply untrue.
    #[test]
    fn a_measurement_from_the_previous_account_is_dropped() {
        let mut settings = Settings::new();
        let asked_as = settings.epoch();

        settings.depart();

        assert!(!settings.take_measurement(usage(4096), asked_as));
        assert!(
            settings.storage().is_none(),
            "and nothing is drawn in its place"
        );
    }

    /// The same answer, asked for after the change, is the account's own.
    #[test]
    fn a_measurement_for_the_account_on_screen_is_taken() {
        let mut settings = Settings::new();
        settings.depart();
        let asked_as = settings.epoch();

        assert!(settings.take_measurement(usage(4096), asked_as));
        assert_eq!(settings.storage().map(|u| u.database_bytes), Some(4096));
    }

    /// A departure empties the total as well as disowning the query: what
    /// the *old* account occupied is not this one's.
    #[test]
    fn departing_takes_the_total_with_it() {
        let mut settings = Settings::new();
        let epoch = settings.epoch();
        assert!(settings.take_measurement(usage(4096), epoch));

        settings.depart();

        assert!(settings.storage().is_none());
        assert_ne!(settings.epoch(), epoch);
    }

    #[test]
    fn theme_click_roundtrips_palette_and_recent_without_saving_text_size() {
        let mut state = SettingsState::new(ThemeSettings::default());
        let font = state.original.font_size;
        state.draft.font_size += 2.;
        state.draft.preset = Preset::TokyoNightLight;
        state.draft.palette = state.draft.preset.palette();
        state.save_theme(|saved| {
            let restored = ThemeSettings::resolve(&saved.to_file());
            assert_eq!(restored.preset, Preset::TokyoNightLight);
            assert_eq!(restored.palette, Preset::TokyoNightLight.palette());
            assert_eq!(restored.font_size, font);
            assert_eq!(restored.recent.first(), Some(&Preset::TokyoNightLight));
            Ok("memory".into())
        });
        state.draft.font_size = font;
        assert!(!state.is_dirty());
    }

    #[test]
    fn wallpaper_click_preserves_other_drafts_and_retries_failed_writes() {
        let mut state = SettingsState::new(ThemeSettings::default());
        let initial = state.original.wallpaper;
        state.draft.font_size += 2.;
        state.draft.wallpaper = crate::theme::wallpaper::Wallpaper::BlueTide;
        let change =
            |saved: &mut ThemeSettings, draft: &ThemeSettings| saved.wallpaper = draft.wallpaper;
        state.save_choice(change, |_| Err("read only".into()));
        assert_eq!(state.original.wallpaper, initial);
        assert!(!state.draft.problems.is_empty());
        let font = state.original.font_size;
        state.save_choice(change, |saved| {
            assert_eq!(saved.font_size, font);
            Ok("memory".into())
        });
        assert_eq!(state.original.wallpaper, state.draft.wallpaper);
        assert!(state.draft.problems.is_empty());
        assert!(state.is_dirty());
    }

    #[test]
    fn follow_system_choices_are_dirty_and_saved_alone() {
        use crate::theme::Preset;
        let mut state = SettingsState::new(ThemeSettings::default());
        state.draft.follow_system = true;
        state.draft.dark_theme = Preset::Nord;
        assert!(state.is_dirty());
        let mut written = None;
        state.save_choice(
            |saved, draft| saved.follow_system = draft.follow_system,
            |s| {
                written = Some(s.clone());
                Ok(String::new())
            },
        );
        let written = written.unwrap();
        assert!(written.follow_system);
        assert_eq!(written.dark_theme, Preset::ClassicDark);
    }

    #[test]
    fn saving_a_picked_preset_also_saves_follow_off() {
        use crate::theme::Preset;
        let mut state = SettingsState::new(ThemeSettings {
            follow_system: true,
            ..ThemeSettings::default()
        });
        state.draft.choose_preset(Preset::Nord);
        let mut written = None;
        state.save_theme(|s| {
            written = Some(s.clone());
            Ok(String::new())
        });
        let written = written.unwrap();
        assert_eq!(written.preset, Preset::Nord);
        assert!(!written.follow_system);
    }

    #[test]
    fn accent_picker_follows_the_drawn_classic_theme() {
        use crate::theme::Preset;
        let mut draft = ThemeSettings::default();
        assert!(shows_accents(&draft, draft.preset));
        draft.follow_system = true;
        assert!(shows_accents(&draft, Preset::ClassicLight));
        assert!(shows_accents(&draft, Preset::ClassicDark));
        assert!(!shows_accents(&draft, Preset::Nord));
        draft.preset = Preset::Dracula;
        draft.palette = Preset::Dracula.palette();
        assert!(!shows_accents(&draft, Preset::ClassicDark));
    }

    #[test]
    fn a_fresh_draft_is_clean() {
        assert!(!SettingsState::new(ThemeSettings::default()).is_dirty());
    }

    #[test]
    fn changing_any_dimension_marks_it_dirty() {
        for mutate in [
            (|s: &mut SettingsState| s.draft.density = Density::Compact) as fn(&mut SettingsState),
            |s: &mut SettingsState| s.draft.font_size = 18.0,
            |s: &mut SettingsState| s.draft.motion = crate::motion::MotionLevel::Off,
            |s: &mut SettingsState| s.draft.wallpaper = crate::theme::wallpaper::Wallpaper::Plain,
            |s: &mut SettingsState| {
                s.draft.doodle_size = crate::theme::doodle::DoodleSize::Large;
            },
            |s: &mut SettingsState| s.draft.reduce_transparency = true,
            |s: &mut SettingsState| {
                s.draft.window_material = crate::theme::window_material::WindowMaterial::Glass
            },
            |s: &mut SettingsState| {
                s.draft.see_through = crate::theme::window_material::SeeThrough::Frame
            },
            |s: &mut SettingsState| s.draft.message_scale = 110,
            |s: &mut SettingsState| s.draft.language = crate::i18n::Language::Portuguese,
            |s: &mut SettingsState| s.draft.preset = Preset::TokyoNightLight,
            |s: &mut SettingsState| s.draft.palette.primary = crate::theme::Rgb::new(0xff00ff),
            |s: &mut SettingsState| s.draft.follow_accent = true,
            |s: &mut SettingsState| s.draft.winter = Some(Preset::WinterDark),
        ] {
            let mut state = SettingsState::new(ThemeSettings::default());
            mutate(&mut state);
            assert!(state.is_dirty());
        }
    }

    #[test]
    fn section_ids_are_distinct() {
        let mut ids: Vec<&str> = SettingsSection::all().map(|s| s.id()).collect();
        let listed = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), listed);
        // The two that are not listed have a page to go back to.
        for section in [SettingsSection::Plugins, SettingsSection::Advanced] {
            assert!(!ids.contains(&section.id()));
            assert!(ids.contains(&section.parent().unwrap().id()));
        }
    }
}
