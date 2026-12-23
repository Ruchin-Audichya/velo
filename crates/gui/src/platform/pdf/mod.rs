//! The browser owns file opening on web. Native PDFs have an isolated renderer.
use std::path::Path;

#[cfg(not(target_family = "wasm"))]
mod imp;
#[cfg(target_family = "wasm")]
mod imp {
    pub(super) fn worker() -> bool {
        false
    }
    pub(super) fn open(path: &std::path::Path, cx: &mut gpui::App) {
        cx.open_with_system(path);
    }
}
pub fn worker() -> bool {
    imp::worker()
}
pub fn open(path: &Path, cx: &mut gpui::App) {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
    {
        imp::open(path, cx);
    } else {
        cx.open_with_system(path);
    }
}
pub fn preview(path: &Path, cx: &mut gpui::App) {
    imp::open(path, cx)
}

#[cfg(all(test, target_os = "windows"))]
pub(crate) use imp::review;
