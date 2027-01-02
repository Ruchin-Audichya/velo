//! The window: a GPUI front end for the account the daemon holds.
//!
//! It owns no session. `velo` reaches `velod` and starts one if
//! nobody answers, because there is exactly one WhatsApp session per user and
//! it lives in that process. So what this crate has is the protocol, the
//! drawing, and video decode, which writes straight into `gpui::RenderImage`
//! and is not reusable off GPUI.
//!
//! The same crate builds for `wasm32-unknown-unknown`, where this `main`
//! becomes the module's start function and the daemon is one the page starts
//! in its own address space. Everything that differs there lives in
//! `platform/`, so no component above it learns that browsers exist.

// No console window beside the GUI on Windows release builds: opening
// `velo.exe` used to pop a terminal with the daemon in it. Debug keeps
// its console so `cargo run` still shows logs where they can be read.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod assets;
mod components;
mod glide;
mod i18n;
mod improve;
mod labs;
mod motion;
#[cfg(windows)]
mod own_notification;
mod platform;
#[cfg(windows)]
mod qa_app;
#[cfg(any(windows, test))]
mod qa_trace;
#[cfg(not(target_family = "wasm"))]
mod qa_window;
mod responsive;
mod retained_image;
mod session;
mod theme;
mod updates;
mod utils;
mod video;
mod views;
mod winter;

use gpui::{
    App, AppContext, Bounds, Pixels, SharedString, Size, WindowBounds, WindowOptions, px, size,
};
use gpui_component::Root;

use crate::app::{WhatsAppApp, init_app_bindings};

fn qa_mode() -> bool {
    static QA: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *QA.get_or_init(|| {
        let mut args = std::env::args_os().skip(1);
        cfg!(windows)
            && args.next().is_some_and(|arg| arg == "--qa-window")
            && args.next().is_some_and(|arg| arg == "--qa-app")
    })
}

fn developer_mode() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        !cfg!(target_family = "wasm") && std::env::args_os().any(|arg| arg == "--developer-mode")
    })
}

/// The window, on whatever this was built for.
///
/// On the desktop this is the process entry point. Built for wasm and run
/// through `wasm-bindgen`, the same function becomes the module's start
/// function — which is why the platform differences below are `cfg`s inside
/// it rather than two entry points that would drift.
fn main() {
    #[cfg(windows)]
    if qa_mode() {
        if qa_app::isolated() {
            qa_app::record_startup();
            crate::platform::clocks();
            crate::platform::watch_for_departure();
            crate::platform::with_downloaded_fonts(open_the_window);
        }
        return;
    }
    #[cfg(not(target_family = "wasm"))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--qa-window")) {
        qa_window::run();
        return;
    }
    #[cfg(not(target_family = "wasm"))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--qa-layout")) {
        // Before migration, settings, network, single-instance handling or account access.
        responsive::report_layout();
        return;
    }
    if crate::platform::pdf::worker() || velo_speech::worker() {
        return;
    }
    // Before logging, which reads its stored level from the data folder and
    // would otherwise create that folder under the new name first.
    let renamed = velo_platform::legacy_names::migrate();
    crate::platform::logging();
    for line in renamed {
        log::info!("{line}");
    }
    crate::improve::start();
    // Before anything reads it: the first read is what settles the default.
    crate::platform::clocks();
    // Before the session exists, so the ask cannot be missed: `shutdown` keeps
    // a permit for one that arrives early.
    crate::platform::watch_for_departure();
    // Behind whatever this platform has to fetch before it can draw, which on
    // a desktop is nothing and in a page is the emoji face: a font that lands
    // before the first frame avoids initial fallback. Later installations are
    // supported through add_fonts plus a window refresh. See `platform::fonts`.
    // A WhatsApp invite link handed over by the operating system: give
    // it to the window that is already open when there is one, and go
    // away quietly. With no window open it is queued for the one this
    // process is about to create.
    #[cfg(not(target_family = "wasm"))]
    if let Some(link) = crate::platform::startup_link() {
        if crate::forward_invite_link(&link) {
            return;
        }
        crate::platform::deep_link::queue(&link);
    }
    crate::platform::install_url_handler();
    crate::platform::with_downloaded_fonts(open_the_window);
}

/// Hand `url` to the daemon for whichever window already holds it.
/// One bare connect attempt: starting a daemon for this would open a
/// window's worth of machinery to deliver a link to nobody.
#[cfg(not(target_family = "wasm"))]
fn forward_invite_link(url: &str) -> bool {
    let Ok(mut client) = velo_ipc::IpcClient::connect() else {
        return false;
    };
    client
        .request(velo_ipc::wire::request::ClientRequest::DeliverLink {
            url: url.to_string(),
        })
        .is_ok()
}

fn open_the_window() {
    let launch = |cx: &mut App| {
        // Before anything asks for one: a page's text system starts empty and
        // resolving a font it has not been given is a panic, not a fallback.
        crate::platform::fonts(cx);
        if qa_mode() {
            cx.set_app_identity("Velo.QA", "Velo QA");
        } else {
            cx.set_app_identity(crate::platform::window_identity::APP_ID, "Velo");
        }
        gpui_component::init(cx);
        // Reads ~/.config/velo/theme.json over a preset. Cannot fail: a
        // missing or malformed file resolves to the product default and
        // reports what it could not honour in Settings.
        theme::init(cx);
        theme::watch_system_accent(cx);
        init_app_bindings(cx);
        crate::platform::app_menu::install(cx);

        // Where the window was last time, if it knows. A place that no longer
        // suits this screen is corrected by `window_placement` once the window
        // exists; this only chooses where the first frame appears.
        let remembered = crate::platform::window_state::load(cx);
        #[cfg(windows)]
        qa_app::trace("loaded", remembered);
        let window_bounds = remembered.map_or_else(
            || WindowBounds::Windowed(Bounds::centered(None, opening_size(cx), cx)),
            crate::platform::window_state::WindowState::opening_bounds,
        );
        // The place the window is in now. Kept current while it moves,
        // written once it has settled and again when the application quits,
        // which is the last close either of the two platforms gives us. `None`
        // on the web, where the browser owns the tab and there is nothing of
        // ours to place.
        let place = crate::platform::window_state::Shared::default();
        place.set(remembered);
        let place_at_quit = place.clone();
        cx.on_app_quit(move |cx| {
            #[cfg(windows)]
            qa_app::trace("quit_snapshot", place_at_quit.get());
            if let Some(state) = place_at_quit.get() {
                crate::platform::window_state::Record::new(state, cx).save();
            }
            async {}
        })
        .detach();

        let mut options = WindowOptions {
            window_background: theme::material::appearance(cx),
            window_bounds: Some(window_bounds),
            display_id: remembered.and_then(|place| place.display),
            window_min_size: Some(crate::platform::window_state::MIN_SIZE),
            // The app draws its own title strip (`components::window_bar`):
            // the system caption is hidden, and the window's own title is
            // kept for the taskbar and Alt-Tab.
            titlebar: Some(gpui::TitlebarOptions {
                title: Some(SharedString::from("Velo")),
                ..gpui_component::TitleBar::title_bar_options()
            }),
            app_owns_titlebar_drag: true,
            ..Default::default()
        };
        if qa_mode() {
            if let Some(bar) = options.titlebar.as_mut() {
                bar.title = Some("Velo QA | Dummy account".into());
            }
        } else {
            crate::platform::window_identity::apply(&mut options, cx);
        }
        #[cfg(windows)]
        let observed = place.clone();
        #[cfg(windows)]
        let (view_tx, view_rx) = smol::channel::bounded(1);
        #[cfg(windows)]
        let (control, events) = qa_mode()
            .then(crate::session::qa_channel)
            .map(|(sender, events)| (sender.ui(), events))
            .unzip();
        let opening = cx.open_window(options, move |window, cx| {
            #[cfg(windows)]
            qa_app::sample("before_placement", window);
            crate::platform::window_placement::keep_title_bar_on_screen(window);
            #[cfg(windows)]
            qa_app::sample("after_placement", window);
            let view = cx.new(WhatsAppApp::new);
            #[cfg(windows)]
            if let Some(events) = events {
                let _ = view_tx.try_send(view.downgrade());
                view.update(cx, |app, cx| {
                    app.set_notification_window(window.window_handle());
                    app.set_modal_window(window.window_handle());
                    app.remember_window_place(place, window, cx);
                    app.qa_events(events, cx);
                    app.load_qa_chats(cx);
                });
                return cx.new(|cx| Root::new(view, window, cx));
            }
            let unsent = view.downgrade();
            cx.on_app_quit(move |cx| {
                let _ = unsent.update(cx, |app, cx| {
                    app.save_drafts_now(cx);
                    app.install_update_on_close(cx);
                });
                async {}
            })
            .detach();
            let notification_view = view.downgrade();
            let notification_window = window.window_handle();
            let app_notification_window = notification_window;
            cx.on_system_notification_response(move |response, cx| {
                let tag = response.tag.to_string();
                cx.dismiss_system_notification(&tag).detach();
                cx.activate(true);
                if notification_window
                    .update(cx, |_, window, cx| {
                        window.activate_window();
                        let _ = notification_view.update(cx, |app, cx| {
                            app.open_system_notification(&tag, window, cx);
                        });
                    })
                    .is_err()
                {
                    log::debug!("notification activated after its window closed");
                }
            });
            // Registering the callback initializes GPUI's notification
            // center and installs its response delegate. Ask only after
            // that delegate exists, and before the session can deliver an
            // incoming message.
            crate::platform::request_notification_authorization();
            #[cfg(windows)]
            own_notification::start(view.downgrade(), app_notification_window, cx);
            // The theme file is watched for the window's whole life,
            // not for the part of it that is pairing. Armed from the
            // pairing screen alone, a window that opened onto an
            // already-linked daemon — the ordinary case, since the
            // daemon outlives the window — never polled it at all,
            // and edits to an existing `theme.json` did nothing until
            // the next restart.
            view.update(cx, |app, cx| {
                app.set_notification_window(app_notification_window);
                // Beside it, so the send-confirmation modal can build
                // its caption field from event continuations that hold
                // the app but no window.
                app.set_modal_window(window.window_handle());
                app.remember_window_place(place, window, cx);
                app.watch_theme_file(cx);
                // After the window exists, so the ten seconds a cold
                // start can spend waiting for a daemon to come up are
                // spent under the loading screen rather than in front
                // of nothing.
                app.start(cx);
            });
            cx.new(|cx| Root::new(view, window, cx))
        });
        cx.spawn(async move |cx| {
            match opening.await {
                // When the tray starts Velo, the daemon is not the active
                // application. Bring the new window forward once it exists.
                Ok(_handle) => {
                    cx.update(|cx| cx.activate(true));
                    #[cfg(windows)]
                    if let Some(sender) = control {
                        let handle = _handle.into();
                        let Ok(view) = view_rx.try_recv() else {
                            cx.update(|cx| cx.quit());
                            return;
                        };
                        let ui = qa_app::Ui::new(view);
                        qa_app::serve(handle, cx, remembered, observed, sender, ui).await;
                    }
                }
                Err(error) => {
                    log::error!("Failed to open main window: {error}");
                    cx.update(|cx| cx.quit());
                }
            }
        })
        .detach();
    };

    let application = crate::platform::application().with_assets(assets::Assets);

    // Who owns the run loop is a platform question, and it is answered
    // beneath `platform/` like every other one: a desktop blocks here for the
    // life of the process and a page hands the loop back to the browser.
    crate::platform::run(application, launch);
}

/// How big the window opens.
///
/// The design's own size, or the screen's, whichever is smaller. A window
/// that opens larger than the display is not a window someone can resize
/// back: a handheld running a bare compositor has no title bar to drag and
/// no keyboard shortcut to tile with, so it simply loses whatever fell off
/// the edges. Nothing here decides how the interface *looks* at that size —
/// that is `theme::fit_to_viewport`, from whatever size the window ends up.
fn opening_size(cx: &App) -> Size<Pixels> {
    const DESIGN: Size<Pixels> = Size {
        width: px(1440.0),
        height: px(900.0),
    };

    let Some(display) = cx.primary_display() else {
        return DESIGN;
    };
    // The visible bounds are the work area — the screen minus the taskbar —
    // and what is sized here is the window's *content*: Windows adds the
    // title bar and borders outside it. Leaving room for them (and a little
    // air) is what lets the finished window open inside the screen instead
    // of taller than it. `window_placement` corrects whatever still does not
    // fit, using the real frame once it exists.
    const CHROME: Size<Pixels> = Size {
        width: px(32.0),
        height: px(64.0),
    };
    let screen = display.visible_bounds().size;
    size(
        DESIGN.width.min(screen.width - CHROME.width),
        DESIGN.height.min(screen.height - CHROME.height),
    )
}
