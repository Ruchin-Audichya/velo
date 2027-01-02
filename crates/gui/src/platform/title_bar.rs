//! Whether somebody other than Velo can draw the window's title bar.

use std::sync::OnceLock;

use gpui::{Decorations, Window, WindowOptions};

/// Everywhere but on a page, which has none.
pub const OFFERED_BY_SYSTEM: bool = cfg!(any(target_os = "linux", windows, target_os = "macos"));

/// Windows and macOS give a window its title bar when they open it. A Linux
/// window manager can be asked at any time.
pub const SETTLED_AT_OPENING: bool = cfg!(any(windows, target_os = "macos"));

/// What the window was opened with, where that settles it.
static OPENED_WITH: OnceLock<bool> = OnceLock::new();

/// Open the window with the system's own title bar, where it is asked for now.
pub fn apply(options: &mut WindowOptions, system: bool) {
    if !SETTLED_AT_OPENING {
        return;
    }
    let system = *OPENED_WITH.get_or_init(|| system);
    if system {
        if let Some(bar) = &mut options.titlebar {
            bar.appears_transparent = false;
            bar.traffic_light_position = None;
        }
        options.app_owns_titlebar_drag = false;
    }
}

/// Whether the system draws the title bar of `window` now, given the choice.
///
/// On Linux that needs a window manager that decorates windows. Where the
/// desktop expects the app to do it, the strip stays whatever was chosen, or
/// the window would have no buttons and nothing to drag it by.
pub fn drawn_by_system(chosen: bool, window: &Window) -> bool {
    if SETTLED_AT_OPENING {
        return OPENED_WITH.get().copied().unwrap_or_default();
    }
    OFFERED_BY_SYSTEM && chosen && matches!(window.window_decorations(), Decorations::Server)
}
