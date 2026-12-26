//! The accent colour the person chose for their computer, and news of it
//! changing.
//!
//! Windows and macOS have one. A page is not told, and on Linux it would take
//! a settings-portal connection Velo does not otherwise hold, so both answer
//! `None` and Settings does not offer to follow it.

use crate::theme::Rgb;

/// The system's accent colour, or `None` where there is none to read.
pub fn current() -> Option<Rgb> {
    imp::current()
}

/// Call `changed` whenever the system's colours may have moved, for the life
/// of the process. Call this once.
///
/// It runs on whatever thread the platform chooses, so it should only wake
/// something that reads [`current`]. Returns whether it will ever be called.
pub fn watch(changed: impl Fn() + Send + 'static) -> bool {
    imp::watch(changed)
}

#[cfg(windows)]
mod imp {
    use std::sync::OnceLock;

    use windows::Foundation::TypedEventHandler;
    use windows::UI::ViewManagement::{UIColorType, UISettings};

    use super::Rgb;

    pub(super) fn current() -> Option<Rgb> {
        let colour = UISettings::new()
            .and_then(|settings| settings.GetColorValue(UIColorType::Accent))
            .inspect_err(|err| log::debug!("no system accent colour: {err}"))
            .ok()?;
        Some(Rgb::new(u32::from_be_bytes([
            0, colour.R, colour.G, colour.B,
        ])))
    }

    pub(super) fn watch(changed: impl Fn() + Send + 'static) -> bool {
        /// The registration lasts only as long as the object it was made on.
        static WATCHED: OnceLock<UISettings> = OnceLock::new();
        let registered = UISettings::new().and_then(|settings| {
            settings.ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
                changed();
                Ok(())
            }))?;
            Ok(settings)
        });
        match registered {
            Ok(settings) => WATCHED.set(settings).is_ok(),
            Err(err) => {
                log::warn!("the system accent colour will not be followed live: {err}");
                false
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::{NSColor, NSColorSpace, NSSystemColorsDidChangeNotification};
    use objc2_foundation::{NSNotification, NSNotificationCenter};

    use super::Rgb;

    pub(super) fn current() -> Option<Rgb> {
        // The accent is a dynamic colour in no promised colour space, and
        // asking one that is not RGB for its red raises an exception.
        let colour =
            NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
        let channel = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        Some(Rgb::new(u32::from_be_bytes([
            0,
            channel(colour.redComponent()),
            channel(colour.greenComponent()),
            channel(colour.blueComponent()),
        ])))
    }

    pub(super) fn watch(changed: impl Fn() + Send + 'static) -> bool {
        let block = RcBlock::new(move |_: NonNull<NSNotification>| changed());
        // SAFETY: the name is AppKit's own, there is no sender to filter by,
        // and the block owns only the `Send` closure it calls. The centre
        // keeps the registration until it is removed, which it never is.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSSystemColorsDidChangeNotification),
                None,
                None,
                &block,
            );
        }
        true
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use super::Rgb;

    pub(super) fn current() -> Option<Rgb> {
        None
    }

    pub(super) fn watch(_: impl Fn() + Send + 'static) -> bool {
        false
    }
}
