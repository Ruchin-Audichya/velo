//! What the window itself is made of: opaque, or a material the desktop draws
//! behind it.
//!
//! GPUI covers the blur and the two Mica materials. Acrylic, and which of its
//! light and dark versions Windows draws, are attributes of the window that
//! only Windows has, so they are set here.

use gpui::WindowBackgroundAppearance;

/// Where the window is running, in as much detail as its materials depend on.
///
/// Each build only ever finds itself on one of these; the choices for the
/// others are kept in one table and tested together.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Windows { build: u32 },
    MacOs,
    Linux { blurs: bool },
    Web,
}

/// Everything the desktop is told about the window's background.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backdrop {
    pub appearance: WindowBackgroundAppearance,
    /// Swap the material GPUI turned on for Acrylic.
    pub acrylic: bool,
    /// Which version of the material to draw. `None` follows the system.
    pub dark: Option<bool>,
}

impl Default for Backdrop {
    fn default() -> Self {
        Self {
            appearance: WindowBackgroundAppearance::Opaque,
            acrylic: false,
            dark: None,
        }
    }
}

pub fn desktop() -> Desktop {
    imp::desktop()
}

/// Whether the system lets windows be see-through: its transparency switch is
/// on and no high-contrast theme is in use.
pub fn allowed() -> bool {
    imp::allowed()
}

/// Put `backdrop` on the window, in place of whatever it had.
pub fn apply(window: &gpui::Window, backdrop: Backdrop, system_dark: bool) {
    // Windows keeps the blur and the materials apart and GPUI only ever
    // touches one of them, so both are cleared before either is set.
    window.set_background_appearance(WindowBackgroundAppearance::Opaque);
    imp::clear(window);
    window.set_background_appearance(backdrop.appearance);
    imp::dress(
        window,
        backdrop.acrylic,
        backdrop.dark.unwrap_or(system_dark),
    );
}

#[cfg(windows)]
mod imp {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::UI::ViewManagement::{AccessibilitySettings, UISettings};
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Dwm::{
        DWMSBT_AUTO, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
    };
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;

    pub(super) fn desktop() -> super::Desktop {
        static BUILD: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
        let build = *BUILD.get_or_init(|| {
            let mut version = OSVERSIONINFOW {
                dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
                ..Default::default()
            };
            // Unlike `GetVersionEx`, this one answers without a manifest.
            if unsafe { RtlGetVersion(&mut version) } == 0 {
                version.dwBuildNumber
            } else {
                0
            }
        });
        super::Desktop::Windows { build }
    }

    pub(super) fn allowed() -> bool {
        AccessibilitySettings::new()
            .and_then(|s| s.HighContrast())
            .is_ok_and(|on| !on)
            && UISettings::new()
                .and_then(|s| s.AdvancedEffectsEnabled())
                .unwrap_or(false)
    }

    pub(super) fn clear(window: &gpui::Window) {
        set(window, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_AUTO);
    }

    pub(super) fn dress(window: &gpui::Window, acrylic: bool, dark: bool) {
        if acrylic {
            // Acrylic, in the interface's words, is what a "transient" window
            // such as a menu is made of.
            set(window, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW);
        }
        set(window, DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark));
    }

    /// Both attributes take a 32-bit value. Older versions of Windows refuse
    /// the ones they do not know, which leaves the window as it was.
    fn set(window: &gpui::Window, attribute: i32, value: i32) {
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        unsafe {
            DwmSetWindowAttribute(
                handle.hwnd.get() as HWND,
                attribute as u32,
                (&raw const value).cast(),
                size_of::<i32>() as u32,
            );
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    pub(super) fn desktop() -> super::Desktop {
        super::Desktop::MacOs
    }

    pub(super) fn allowed() -> bool {
        let workspace: *mut AnyObject = unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] };
        if workspace.is_null() {
            return false;
        }
        let reduced: bool =
            unsafe { msg_send![workspace, accessibilityDisplayShouldReduceTransparency] };
        !reduced
    }

    pub(super) fn clear(_: &gpui::Window) {}
    pub(super) fn dress(_: &gpui::Window, _: bool, _: bool) {}
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    /// A window can ask for transparency anywhere, but only a compositor can
    /// blur what shows through. KDE's does on Wayland, through a protocol GPUI
    /// speaks; elsewhere other windows would show through sharp.
    pub(super) fn desktop() -> super::Desktop {
        let set = |name| std::env::var(name).unwrap_or_default();
        super::Desktop::Linux {
            blurs: !set("WAYLAND_DISPLAY").is_empty()
                && set("XDG_CURRENT_DESKTOP")
                    .split(':')
                    .any(|name| name.eq_ignore_ascii_case("kde")),
        }
    }

    pub(super) fn allowed() -> bool {
        true
    }

    pub(super) fn clear(_: &gpui::Window) {}
    pub(super) fn dress(_: &gpui::Window, _: bool, _: bool) {}
}

#[cfg(target_family = "wasm")]
mod imp {
    pub(super) fn desktop() -> super::Desktop {
        super::Desktop::Web
    }

    pub(super) fn allowed() -> bool {
        false
    }

    pub(super) fn clear(_: &gpui::Window) {}
    pub(super) fn dress(_: &gpui::Window, _: bool, _: bool) {}
}
