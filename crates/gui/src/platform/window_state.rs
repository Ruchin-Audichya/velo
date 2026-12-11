//! Where the window was, so the next launch opens there.
//!
//! The document is one small object beside `theme.json`, and like the theme it
//! is only ever a hint: a missing, unreadable or nonsensical file opens the
//! default window rather than stopping the launch. The placement pass that
//! runs when the window appears still has the final say, so a place saved on a
//! monitor that is no longer attached cannot leave the title bar off screen.
//!
//! A page has no surface of its own to place — the browser owns the tab — so
//! the web build remembers nothing and restores nothing.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Bounds, Pixels, Size, Window, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

/// The smallest window that opens, shared by the opening options and the
/// restore check so a remembered size cannot open below it either.
pub const MIN_SIZE: Size<Pixels> = size(px(320.0), px(280.0));

/// A restored window larger than this is a broken file, not a screen.
const MAX_SIZE: Size<Pixels> = size(px(65_536.0), px(65_536.0));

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
    /// end of the launch that should have remembered it.
    pub fn of(window: &Window) -> Option<Self> {
        let (bounds, maximized) = match window.window_bounds() {
            WindowBounds::Maximized(bounds) => (bounds, true),
            WindowBounds::Windowed(bounds) | WindowBounds::Fullscreen(bounds) => (bounds, false),
        };
        believable(bounds).map(|bounds| Self { bounds, maximized })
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

/// The remembered window, if there is a believable one.
pub fn load() -> Option<WindowState> {
    imp::load()
}

/// Remember `state` for the next launch.
pub fn save(state: WindowState) {
    imp::save(state);
}

/// The document exactly as it is written.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Stored {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    maximized: bool,
}

impl From<WindowState> for Stored {
    fn from(state: WindowState) -> Self {
        Self {
            x: state.bounds.origin.x.as_f32(),
            y: state.bounds.origin.y.as_f32(),
            width: state.bounds.size.width.as_f32(),
            height: state.bounds.size.height.as_f32(),
            maximized: state.maximized,
        }
    }
}

impl Stored {
    /// The place this names, or `None` when it names none.
    fn into_state(self) -> Option<WindowState> {
        let bounds = Bounds {
            origin: point(px(self.x), px(self.y)),
            size: size(px(self.width), px(self.height)),
        };
        believable(bounds).map(|bounds| WindowState {
            bounds,
            maximized: self.maximized,
        })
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
    use super::{Stored, WindowState};

    fn path() -> Option<std::path::PathBuf> {
        Some(crate::platform::prefs::config_dir()?.join("window.json"))
    }

    pub(super) fn load() -> Option<WindowState> {
        let path = path()?;
        let raw = match std::fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                log::warn!("could not read {}: {error}", path.display());
                return None;
            }
        };
        match serde_json::from_str::<Stored>(&raw) {
            Ok(stored) => stored.into_state(),
            Err(error) => {
                log::warn!("ignoring {}: {error}", path.display());
                None
            }
        }
    }

    pub(super) fn save(state: WindowState) {
        let Some(path) = path() else {
            return;
        };
        let Ok(document) = serde_json::to_string(&Stored::from(state)) else {
            return;
        };
        if let Err(error) = crate::platform::prefs::replace_document(&path, &document) {
            log::warn!("could not save window placement: {error}");
        }
    }
}

#[cfg(target_family = "wasm")]
mod imp {
    use super::WindowState;

    pub(super) fn load() -> Option<WindowState> {
        None
    }

    pub(super) fn save(_: WindowState) {}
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
        }
    }

    #[test]
    fn a_place_round_trips_through_the_document() {
        let place = state(-1200.0, -40.0, 1000.0, 700.0, true);
        assert_eq!(Stored::from(place).into_state(), Some(place));
    }

    #[test]
    fn a_window_smaller_than_the_minimum_is_not_a_place() {
        assert_eq!(Stored::default().into_state(), None);
    }

    /// The last bounds change of a launch can arrive after the window is gone:
    /// the platform reads zeros, or worse, out of a destroyed handle. That
    /// reading must not replace the place the launch is supposed to remember.
    #[test]
    fn a_destroyed_window_is_not_a_place() {
        let gone = state(7.2, 3.2, -14.4, -7.2, false);
        assert_eq!(believable(gone.bounds), None);
        assert_eq!(Stored::from(gone).into_state(), None);
    }

    #[test]
    fn a_window_larger_than_any_screen_is_grown_down_to_the_ceiling() {
        let huge = Stored {
            x: 0.0,
            y: 0.0,
            width: f32::MAX,
            height: f32::MAX,
            maximized: false,
        };
        let bounds = huge.into_state().expect("still a place").bounds;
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
        let broken = Stored {
            x: f32::NAN,
            y: 0.0,
            width: 1000.0,
            height: 700.0,
            maximized: false,
        };
        assert_eq!(broken.into_state(), None);
    }
}
