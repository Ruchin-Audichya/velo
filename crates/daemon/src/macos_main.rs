//! The daemon's main thread, on macOS.
//!
//! AppKit pins the menu-bar icon to the main thread and only dispatches its
//! clicks and menus while that thread takes events from the application's
//! queue and sends them on — so on this platform the main thread owns the
//! tray and the daemon runs one thread over, under `block_on`, instead of the
//! other way round. Everywhere else the main thread is what blocks and there
//! is no second thread at all.

use std::sync::Arc;

use anyhow::{Context, Result};
use objc2::MainThreadMarker;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSEventMask};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode};

use crate::tray::TrayHub;
use crate::tray::macos::MacTray;

/// How long one slice waits for events, in seconds. Fifty milliseconds is
/// ages for a click and nothing for a thread that does nothing else.
const SLICE_SECONDS: f64 = 0.05;

/// Dispatch AppKit's events for one slice.
///
/// Spinning the `CFRunLoop` alone is not enough: it services timers and
/// sources, but a mouse event stays in the application's queue until somebody
/// takes it out and hands it to `sendEvent:`, which is what routes it to the
/// status item's view. `NSApplication::run` does exactly this; it is done by
/// hand here because the caller has the tray to pump between slices.
/// Waiting in `nextEventMatchingMask:…` runs the runloop too, so timers and
/// sources are still served.
fn dispatch_events(app: &NSApplication) {
    // A hand-written loop has no pool of its own, and each event is
    // autoreleased: without this they would pile up for the daemon's life.
    autoreleasepool(|_| {
        let deadline = NSDate::dateWithTimeIntervalSinceNow(SLICE_SECONDS);
        // SAFETY: reading the framework's own mode constant, which outlives
        // the process.
        let mode = unsafe { NSDefaultRunLoopMode };
        while let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::Any,
            Some(&deadline),
            mode,
            true,
        ) {
            app.sendEvent(&event);
        }
    });
}

/// Run the daemon with the tray on this thread.
///
/// Builds the icon first, since nothing else may: AppKit answers the main
/// thread and `tray-icon` refuses every other. A tray that would not build
/// is a warning rather than a failure — the daemon is useful headless, the
/// way it is on a bare window manager — and the runloop is pumped either
/// way, so the two paths cannot drift.
pub fn run(runtime: tokio::runtime::Runtime, hub: Arc<TrayHub>) -> Result<()> {
    // The daemon owns an AppKit status item, not a user-facing application.
    // `LSUIElement` is the launch-time declaration; setting the same policy
    // explicitly also covers the unbundled executable the GUI starts and
    // prevents AppKit from briefly registering a second Dock application.
    let mtm = MainThreadMarker::new().context("the macOS daemon is not on the main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    if !app.setActivationPolicy(NSApplicationActivationPolicy::Accessory) {
        log::warn!("AppKit refused the accessory activation policy; a Dock icon may appear");
    }

    let mut tray = match MacTray::start(&hub) {
        Ok(tray) => Some(tray),
        Err(e) => {
            log::warn!("no tray presence: {e}");
            None
        }
    };

    let worker = std::thread::Builder::new()
        .name("velo-main".to_string())
        .spawn({
            let hub = Arc::clone(&hub);
            move || runtime.block_on(super::run(hub))
        })
        .context("starting the daemon worker")?;

    // `NSApplication::run` would do this first; the loop below replaces it.
    app.finishLaunching();

    loop {
        // One slice of events, on the thread AppKit dispatches to. The tray's
        // state is applied from `pump`, not from here.
        dispatch_events(&app);
        if let Some(tray) = tray.as_mut() {
            tray.pump(&hub);
        }
        // The daemon's ending is the worker's: every stop — a signal, the
        // tray's Quit, a socket that cannot bind — resolves inside `run`,
        // and this thread has nothing to decide beyond noticing it did.
        if worker.is_finished() {
            break;
        }
    }

    match worker.join() {
        Ok(outcome) => outcome,
        Err(_) => Err(anyhow::anyhow!("the daemon worker panicked")),
    }
}
