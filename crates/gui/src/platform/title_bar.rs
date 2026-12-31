//! Whether somebody other than Velo can draw the window's title bar.

/// Only Linux window managers offer it. Windows and macOS always leave the
/// strip to the app, and a page has none.
pub const OFFERED_BY_SYSTEM: bool = cfg!(target_os = "linux");
