//! Where the window was, so the next launch opens there.
//!
//! The document is one small object beside `theme.json`, and like the theme it
//! is only ever a hint: a missing, unreadable or nonsensical file opens the
//! default window rather than stopping the launch. The placement pass that
//! runs when the window appears still has the final say, so a place saved on a
//! monitor that is no longer attached cannot leave the title bar off screen.
//!
//! One place is kept for each set of connected screens, besides the last one
//! of all: unplugging a screen moves the window off it, and that must not be
//! what is remembered for when the screen is back.
//!
//! A page has no surface of its own to place — the browser owns the tab — so
//! the web build remembers nothing and restores nothing.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{App, Bounds, DisplayId, Pixels, Size, Window, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

/// The smallest window that opens, shared by the opening options and the
/// restore check so a remembered size cannot open below it either.
pub const MIN_SIZE: Size<Pixels> = size(px(320.0), px(280.0));

/// A restored window larger than this is a broken file, not a screen.
const MAX_SIZE: Size<Pixels> = size(px(65_536.0), px(65_536.0));

/// How long the window has to be still before its place is written down.
pub const SETTLE: std::time::Duration = std::time::Duration::from_millis(800);

/// How many sets of screens keep a place of their own, the latest used first.
const MAX_SETS: usize = 8;

/// The latest place, shared between the window that reports it and the quit
/// handler that writes it down.
pub type Shared = Rc<Cell<Option<WindowState>>>;

/// A place the window can be put back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowState {
    /// The window's outer bounds, in GPUI's logical pixels.
    pub bounds: Bounds<Pixels>,
    /// Whether the window was maximized there.
    pub maximized: bool,
    /// The screen it is on. Bounds alone do not say: on Windows each screen
    /// measures in its own scale, so those of two screens can overlap.
    pub display: Option<DisplayId>,
}

impl WindowState {
    /// Read the place out of a live window, if it still names one.
    ///
    /// Fullscreen is recorded as windowed: restoring it would open a window
    /// with no title bar to leave it by on a layout that does not bind a key
    /// for that. The bounds are still the ones it would return to.
    ///
    /// `None` is the answer after the window has been destroyed but a change
    /// still arrives: `GetWindowPlacement` against a dead handle fails, the
    /// platform reads zeros out of it, and a window with a negative size is
    /// not a place. Recording that would overwrite the last real one at the
    /// end of the launch that should have remembered it. A minimised window
    /// is `None` as well: it no longer says that it was maximized or snapped.
    ///
    /// A snapped window counts where it is, although Windows goes on
    /// reporting the place it had before the snap.
    pub fn of(window: &Window, cx: &App) -> Option<Self> {
        if live::is_minimised(window) {
            return None;
        }
        let (bounds, maximized) = match window.window_bounds() {
            WindowBounds::Maximized(bounds) => (bounds, true),
            WindowBounds::Windowed(bounds) => (
                live::snapped(window).map_or(bounds, |snap| snap.place(bounds)),
                false,
            ),
            WindowBounds::Fullscreen(bounds) => (bounds, false),
        };
        believable(bounds).map(|bounds| Self {
            bounds,
            maximized,
            display: window.display(cx).map(|display| display.id()),
        })
    }

    /// Keep the restore rectangle reachable when a monitor or its scaling changes.
    pub fn fit(mut self, area: Bounds<Pixels>) -> Self {
        self.bounds.size.width = self.bounds.size.width.min(area.size.width);
        self.bounds.size.height = self.bounds.size.height.min(area.size.height);
        self.bounds.origin.x = self
            .bounds
            .origin
            .x
            .max(area.origin.x)
            .min(area.right() - self.bounds.size.width);
        self.bounds.origin.y = self
            .bounds
            .origin
            .y
            .max(area.origin.y)
            .min(area.bottom() - self.bounds.size.height);
        self
    }

    /// How GPUI should open the window at this place.
    pub fn opening_bounds(self) -> WindowBounds {
        if self.maximized {
            WindowBounds::Maximized(self.bounds)
        } else {
            WindowBounds::Windowed(self.bounds)
        }
    }
}

/// The remembered window for the screens connected now, if there is a
/// believable one. Its `display` is the screen to open it on.
pub fn load(cx: &App) -> Option<WindowState> {
    imp::load()?.place_on(&screens(cx))
}

/// A place and the screens it was read under, ready to be written.
pub struct Record {
    state: WindowState,
    screens: Vec<Screen>,
}

impl Record {
    pub fn new(state: WindowState, cx: &App) -> Self {
        Self {
            state,
            screens: screens(cx),
        }
    }

    /// Remember it for the next launch. Writes only what is new.
    pub fn save(self) {
        #[cfg(windows)]
        crate::qa_app::trace("save_requested", Some(self.state));
        imp::update(|stored| stored.remember(self.state, &self.screens));
    }
}

/// A connected screen.
#[derive(Clone, Debug)]
struct Screen {
    id: DisplayId,
    bounds: Bounds<Pixels>,
    /// Without the taskbar.
    usable: Bounds<Pixels>,
    primary: bool,
}

impl Screen {
    /// Names the screen by where it is and how big: `-1080,-480,1080x1920`.
    fn name(&self) -> String {
        let n = |value: Pixels| value.as_f32().round() as i32;
        let Bounds { origin, size } = self.bounds;
        format!(
            "{},{},{}x{}",
            n(origin.x),
            n(origin.y),
            n(size.width),
            n(size.height)
        )
    }
}

fn screens(cx: &App) -> Vec<Screen> {
    let primary = cx.primary_display().map(|display| display.id());
    cx.displays()
        .into_iter()
        .map(|display| Screen {
            id: display.id(),
            bounds: display.bounds(),
            usable: display.visible_bounds(),
            primary: Some(display.id()) == primary,
        })
        .collect()
}

/// Names a set of screens, in whichever order the system lists them.
fn set_name(screens: &[Screen]) -> String {
    let mut names: Vec<String> = screens.iter().map(Screen::name).collect();
    names.sort();
    names.join(" ")
}

/// The document exactly as it is written. The last place stays at the top
/// level, where versions before the sets of screens wrote and read it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
struct Stored {
    #[serde(flatten)]
    last: Place,
    by_screens: Vec<OnScreens>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
struct OnScreens {
    screens: String,
    #[serde(flatten)]
    place: Place,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
struct Place {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    maximized: bool,
    /// The name of the screen it is on, where that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    screen: Option<String>,
}

impl Place {
    fn new(state: WindowState, screens: &[Screen]) -> Self {
        Self {
            x: state.bounds.origin.x.as_f32(),
            y: state.bounds.origin.y.as_f32(),
            width: state.bounds.size.width.as_f32(),
            height: state.bounds.size.height.as_f32(),
            maximized: state.maximized,
            screen: screens
                .iter()
                .find(|screen| OPENS_ON_A_NAMED_SCREEN && Some(screen.id) == state.display)
                .map(Screen::name),
        }
    }

    /// The place this names, or `None` when it names none.
    fn state(&self) -> Option<WindowState> {
        let bounds = Bounds {
            origin: point(px(self.x), px(self.y)),
            size: size(px(self.width), px(self.height)),
        };
        believable(bounds).map(|bounds| WindowState {
            bounds,
            maximized: self.maximized,
            display: None,
        })
    }

    /// The screen it was on, by name or else by where its middle lies. Its
    /// corner would not do: that of a snapped window can lie a few pixels off
    /// the screen, as the window's border is invisible.
    fn screen<'a>(&self, state: WindowState, screens: &'a [Screen]) -> Option<&'a Screen> {
        screens
            .iter()
            .find(|screen| self.screen.as_ref() == Some(&screen.name()))
            .or_else(|| {
                let middle = state.bounds.center();
                screens.iter().find(|s| s.bounds.contains(&middle))
            })
    }
}

/// Whether the window is opened on a screen named to GPUI. On Windows it has
/// to be: a place on any screen but the main one is otherwise replaced by the
/// middle of the main one. Elsewhere the bounds alone keep deciding.
const OPENS_ON_A_NAMED_SCREEN: bool = cfg!(windows);

impl Stored {
    /// Where to open with `screens` connected.
    fn place_on(&self, screens: &[Screen]) -> Option<WindowState> {
        let set = set_name(screens);
        let known = self
            .by_screens
            .iter()
            .find(|entry| entry.screens == set)
            .and_then(|entry| Some((&entry.place, entry.place.state()?)));
        // The same screens as when it was saved, so it still fits them.
        if let Some((place, state)) = known
            && let Some(screen) = place.screen(state, screens)
        {
            #[cfg(windows)]
            crate::qa_app::trace("matched_screen_set", Some(state));
            return Some(WindowState {
                display: OPENS_ON_A_NAMED_SCREEN.then_some(screen.id),
                ..state
            });
        }
        let state = self.last.state()?;
        #[cfg(windows)]
        crate::qa_app::trace("fallback_placement", Some(state));
        let screen = self
            .last
            .screen(state, screens)
            .or_else(|| screens.iter().find(|screen| screen.primary))?;
        Some(WindowState {
            display: OPENS_ON_A_NAMED_SCREEN.then_some(screen.id),
            ..state.fit(screen.usable)
        })
    }

    fn remember(&mut self, state: WindowState, screens: &[Screen]) {
        self.last = Place::new(state, screens);
        // No screens at all, as during a remote session's start, is no set.
        if screens.is_empty() {
            return;
        }
        let set = set_name(screens);
        let place = self.last.clone();
        if let Some(entry) = self.by_screens.iter_mut().find(|e| e.screens == set) {
            entry.place = place;
            return;
        }
        let entry = OnScreens {
            screens: set,
            place,
        };
        self.by_screens.insert(0, entry);
        self.by_screens.truncate(MAX_SETS);
    }
}

/// A snapped window: the rectangle Windows would restore it to and the one it
/// has, as left, top, right and bottom in screen pixels.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
struct Snap {
    normal: [i32; 4],
    actual: [i32; 4],
    scale: f32,
}

impl Snap {
    /// `reported` is GPUI's reading of the normal rectangle; the snapped one
    /// differs from it by as much as the two rectangles do.
    fn place(&self, reported: Bounds<Pixels>) -> Bounds<Pixels> {
        let by = |side: usize| px((self.actual[side] - self.normal[side]) as f32 / self.scale);
        Bounds {
            origin: point(reported.origin.x + by(0), reported.origin.y + by(1)),
            size: size(
                reported.size.width + by(2) - by(0),
                reported.size.height + by(3) - by(1),
            ),
        }
    }
}

/// What GPUI does not tell about the window on the screen.
#[cfg(windows)]
mod live {
    use super::Snap;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, GetWindowRect, IsIconic, IsWindowArranged, WINDOWPLACEMENT,
    };

    fn handle(window: &gpui::Window) -> Option<HWND> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
            _ => None,
        }
    }

    pub(super) fn is_minimised(window: &gpui::Window) -> bool {
        // A plain query about our own window.
        handle(window).is_some_and(|hwnd| unsafe { IsIconic(hwnd) } != 0)
    }

    pub(super) fn snapped(window: &gpui::Window) -> Option<Snap> {
        let hwnd = handle(window)?;
        let mut placement = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        let mut actual = RECT::default();
        // Queries about our own window, into structs that outlive the calls.
        let read = unsafe {
            IsWindowArranged(hwnd) != 0
                && GetWindowPlacement(hwnd, &mut placement) != 0
                && GetWindowRect(hwnd, &mut actual) != 0
        };
        let sides = |r: RECT| [r.left, r.top, r.right, r.bottom];
        read.then(|| Snap {
            normal: sides(placement.rcNormalPosition),
            actual: sides(actual),
            scale: window.scale_factor(),
        })
    }
}

#[cfg(not(windows))]
mod live {
    pub(super) fn is_minimised(_: &gpui::Window) -> bool {
        false
    }

    pub(super) fn snapped(_: &gpui::Window) -> Option<super::Snap> {
        None
    }
}

/// Reject a place no window could have, and stop a huge one from opening
/// larger than any screen.
fn believable(bounds: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
    let (width, height) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
    let finite = [
        bounds.origin.x.as_f32(),
        bounds.origin.y.as_f32(),
        width,
        height,
    ]
    .into_iter()
    .all(f32::is_finite);
    if !finite || width < MIN_SIZE.width.as_f32() || height < MIN_SIZE.height.as_f32() {
        return None;
    }
    Some(Bounds {
        origin: bounds.origin,
        size: size(
            px(width.min(MAX_SIZE.width.as_f32())),
            px(height.min(MAX_SIZE.height.as_f32())),
        ),
    })
}

#[cfg(not(target_family = "wasm"))]
mod imp {
    use super::Stored;

    fn path() -> Option<std::path::PathBuf> {
        Some(crate::platform::prefs::config_dir()?.join("window.json"))
    }

    pub(super) fn load() -> Option<Stored> {
        let path = path()?;
        let raw = match std::fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                log::warn!("could not read {}: {error}", path.display());
                return None;
            }
        };
        match serde_json::from_str(&raw) {
            Ok(stored) => Some(stored),
            Err(error) => {
                log::warn!("ignoring {}: {error}", path.display());
                None
            }
        }
    }

    /// Change the document, and write it if that made a difference.
    pub(super) fn update(change: impl FnOnce(&mut Stored)) {
        // The save after a move is on a background thread, and quitting can
        // come while it writes.
        static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _writing = WRITING.lock().unwrap_or_else(|error| error.into_inner());
        let Some(path) = path() else {
            return;
        };
        let before = load();
        let mut stored = before.clone().unwrap_or_default();
        change(&mut stored);
        #[cfg(windows)]
        if crate::qa_mode() {
            crate::qa_app::trace("save_locked", stored.last.state());
        }
        if before.as_ref() == Some(&stored) {
            #[cfg(windows)]
            crate::qa_app::trace("unchanged", None);
            return;
        }
        let Ok(document) = serde_json::to_string(&stored) else {
            return;
        };
        if let Err(error) = crate::platform::prefs::replace_document(&path, &document) {
            #[cfg(windows)]
            crate::qa_app::trace("write_failed", None);
            log::warn!("could not save window placement: {error}");
        } else {
            #[cfg(windows)]
            if crate::qa_mode() {
                crate::qa_app::trace("written", stored.last.state());
            }
        }
    }
}

#[cfg(target_family = "wasm")]
mod imp {
    use super::Stored;

    pub(super) fn load() -> Option<Stored> {
        None
    }

    pub(super) fn update(_: impl FnOnce(&mut Stored)) {}
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    fn state(x: f32, y: f32, width: f32, height: f32, maximized: bool) -> WindowState {
        WindowState {
            bounds: Bounds {
                origin: point(px(x), px(y)),
                size: size(px(width), px(height)),
            },
            maximized,
            display: None,
        }
    }

    fn screen(id: u64, x: f32, y: f32, width: f32, height: f32) -> Screen {
        let bounds = state(x, y, width, height, false).bounds;
        Screen {
            id: DisplayId::new(id),
            bounds,
            usable: bounds,
            primary: id == 1,
        }
    }

    fn wide() -> Screen {
        screen(1, 0., 0., 5120., 1440.)
    }

    fn portrait() -> Screen {
        screen(2, -1080., -480., 1080., 1920.)
    }

    fn reread(stored: &Stored) -> Stored {
        serde_json::from_str(&serde_json::to_string(stored).unwrap()).unwrap()
    }

    #[test]
    fn qa_restart_selects_the_last_write_for_the_same_screen() {
        let mut stored = Stored::default();
        let normal = state(230., 150., 890., 610., false);
        let enlarged = state(230., 150., 890., 610., true);
        for place in [normal, enlarged, normal] {
            stored.remember(place, &[wide()]);
            let loaded = reread(&stored).place_on(&[wide()]).unwrap();
            assert_eq!(loaded.bounds, place.bounds);
            assert_eq!(loaded.maximized, place.maximized);
        }
    }

    #[test]
    fn a_place_round_trips_through_the_document() {
        let place = state(-1200.0, -40.0, 1000.0, 700.0, true);
        let mut stored = Stored::default();
        stored.remember(place, &[wide(), portrait()]);
        assert_eq!(reread(&stored), stored);
        assert_eq!(stored.last.state(), Some(place));
    }

    #[test]
    fn a_window_smaller_than_the_minimum_is_not_a_place() {
        assert_eq!(Place::default().state(), None);
    }

    /// The last bounds change of a launch can arrive after the window is gone:
    /// the platform reads zeros, or worse, out of a destroyed handle. That
    /// reading must not replace the place the launch is supposed to remember.
    #[test]
    fn a_destroyed_window_is_not_a_place() {
        let gone = state(7.2, 3.2, -14.4, -7.2, false);
        assert_eq!(believable(gone.bounds), None);
        assert_eq!(Place::new(gone, &[]).state(), None);
    }

    #[test]
    fn a_window_larger_than_any_screen_is_grown_down_to_the_ceiling() {
        let huge = Place {
            x: 0.0,
            y: 0.0,
            width: f32::MAX,
            height: f32::MAX,
            maximized: false,
            screen: None,
        };
        let bounds = huge.state().expect("still a place").bounds;
        assert_eq!(bounds.size, MAX_SIZE);
    }

    #[test]
    fn a_removed_monitor_and_oversized_window_fit_the_current_work_area() {
        let saved = state(-2000., -1000., 3000., 1600., true);
        let area = state(0., 24., 1200., 700., false).bounds;
        let fit = saved.fit(area);
        assert_eq!(fit.bounds, area);
        assert!(fit.maximized);
    }

    #[test]
    fn nonsense_does_not_become_a_place() {
        let broken = Place {
            x: f32::NAN,
            y: 0.0,
            width: 1000.0,
            height: 700.0,
            maximized: false,
            screen: None,
        };
        assert_eq!(broken.state(), None);
    }

    /// The document of versions that kept a single place.
    #[test]
    fn an_older_document_still_names_the_place() {
        let old = r#"{"x":-1000.0,"y":-100.0,"width":900.0,"height":700.0,"maximized":true}"#;
        let stored: Stored = serde_json::from_str(old).unwrap();
        let place = stored.place_on(&[wide(), portrait()]).unwrap();
        assert_eq!(place.bounds, state(-1000., -100., 900., 700., true).bounds);
        assert!(place.maximized);
        assert_eq!(
            place.display,
            cfg!(windows).then_some(portrait().id),
            "the screen has to be named, or GPUI opens on the main one"
        );
    }

    #[test]
    fn an_unplugged_screen_keeps_its_place() {
        let both = [wide(), portrait()];
        let beside = state(-1000., -100., 900., 700., false);
        let alone = state(200., 100., 900., 700., false);
        let mut stored = Stored::default();
        stored.remember(beside, &both);
        // Windows moves the window over, and the list of screens is shorter.
        stored.remember(alone, &[wide()]);
        let stored = reread(&stored);
        let on = |screens: &[Screen]| stored.place_on(screens).unwrap().bounds;
        assert_eq!(on(&[wide()]), alone.bounds);
        assert_eq!(on(&both), beside.bounds);
        assert_eq!(on(&[portrait(), wide()]), beside.bounds, "in any order");
        // Screens never seen before: the last place, brought onto them.
        let small = screen(1, 0., 0., 800., 600.);
        assert_eq!(on(std::slice::from_ref(&small)), small.bounds);
    }

    #[test]
    fn only_the_latest_sets_of_screens_are_kept() {
        let mut stored = Stored::default();
        for n in 0..20 {
            let place = state(n as f32, 0., 900., 700., false);
            stored.remember(place, &[screen(1, 0., 0., 2000. + n as f32, 1000.)]);
        }
        assert_eq!(stored.by_screens.len(), MAX_SETS);
        assert_eq!(stored.by_screens[0].place, stored.last);
    }

    /// Snapped to the left of the portrait screen, the window's invisible
    /// border puts its corner off that screen; its middle is still there.
    #[test]
    fn a_place_a_little_off_its_screen_is_left_as_it_is() {
        let both = [wide(), portrait()];
        let place = state(-1081., -480., 1082., 960., false);
        let mut stored = Stored::default();
        stored.remember(place, &both);
        assert_eq!(stored.place_on(&both).unwrap().bounds, place.bounds);
    }

    /// At 200% the second screen begins at 2560 of its own pixels, which on
    /// the main one, at 100%, is its middle.
    #[cfg(windows)]
    #[test]
    fn screens_of_different_scales_are_told_apart() {
        let both = [wide(), screen(2, 2560., 0., 1920., 1080.)];
        let place = WindowState {
            display: Some(both[1].id),
            ..state(2700., 100., 900., 700., false)
        };
        let mut stored = Stored::default();
        stored.remember(place, &both);
        assert_eq!(reread(&stored).place_on(&both), Some(place));
    }

    #[test]
    fn a_snapped_window_is_remembered_where_it_is() {
        let reported = state(-1080., -472., 1080., 920., false).bounds;
        let snap = |scale| Snap {
            normal: [-1087, -476, 7, 460],
            actual: [-1088, 480, 8, 1408],
            scale,
        };
        assert_eq!(
            snap(1.).place(reported),
            state(-1081., 484., 1082., 912., false).bounds
        );
        assert_eq!(
            snap(2.).place(reported),
            state(-1080.5, 6., 1081., 916., false).bounds
        );
    }
}
