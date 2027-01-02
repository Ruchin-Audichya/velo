//! Windows QA controller. Only the handle returned by our own open_window
//! is accepted. The parent owns the profile across child process restarts.
use std::io::Write as _;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use gpui::{AnyWindowHandle, AsyncApp, Window, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::{Value, json};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::System::Threading::{GetStartupInfoW, STARTF_USESHOWWINDOW, STARTUPINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, PostMessageW, SW_MAXIMIZE, SW_MINIMIZE,
    SW_RESTORE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindowAsync, WM_CLOSE,
};

use crate::platform::window_state::{Shared, WindowState};
use crate::qa_window::{capture, read_action, write_reply};
use crate::session::{FromDaemon, QaControl};

pub(crate) struct Ui {
    view: gpui::WeakEntity<crate::app::WhatsAppApp>,
    fault: String,
}

impl Ui {
    pub(crate) fn new(view: gpui::WeakEntity<crate::app::WhatsAppApp>) -> Self {
        Self {
            view,
            fault: "none".into(),
        }
    }

    fn run(&mut self, request: &Value, window: &mut Window, cx: &mut gpui::App) -> Value {
        let Some(view) = self.view.upgrade() else {
            return json!({"error":"view_closed"});
        };
        let verb = request["tool"].as_str().unwrap_or_default();
        let value = request["value"].as_str().unwrap_or_default();
        if verb == "press_key" {
            if !matches!(value, "escape" | "up" | "down" | "left" | "right" | "tab") {
                return json!({"error":"key_unavailable"});
            }
            let Ok(key) = gpui::Keystroke::parse(value) else {
                return json!({"error":"invalid_key"});
            };
            window.dispatch_keystroke(key, cx);
        } else if verb != "inspect" {
            let result = view.update(cx, |app, cx| {
                app.qa_action(verb, value, &mut self.fault, window, cx)
            });
            if let Err(error) = result {
                return json!({"error":error});
            }
        }
        window.refresh();
        Value::Null
    }
}

static LAST_CHANGE: AtomicI64 = AtomicI64::new(0);
static STARTUP: std::sync::OnceLock<Value> = std::sync::OnceLock::new();

pub(crate) fn record_startup() {
    // SAFETY: this output buffer contains only integers and raw pointers.
    let mut info: STARTUPINFOW = unsafe { std::mem::zeroed() };
    // SAFETY: Windows populates a full writable structure for this process.
    // Never serialize handles, desktop names, command lines or environment.
    unsafe { GetStartupInfoW(&mut info) };
    let explicit = info.dwFlags & STARTF_USESHOWWINDOW != 0;
    let show = explicit.then_some(info.wShowWindow);
    let startup = json!({"use_show_window":explicit,"show_window":show});
    record("windows_startup", startup.clone());
    let _ = STARTUP.set(startup);
}

// The parent rotates this file only between processes. The file contains
// window measurements only, never app events, chat contents or user paths.
fn record(event: &str, value: Value) {
    static ROWS: Mutex<Vec<Value>> = Mutex::new(Vec::new());
    let mut rows = ROWS.lock().unwrap_or_else(|e| e.into_inner());
    let ms = wacore::time::now_millis();
    let compacted = crate::qa_trace::push(&mut rows, ms, event, value);
    let Some(root) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let path = std::path::PathBuf::from(root).join("qa-window.jsonl");
    if compacted {
        let mut bytes = Vec::new();
        for row in rows.iter() {
            let _ = writeln!(bytes, "{row}");
        }
        let _ = std::fs::write(path, bytes);
        return;
    }
    let mut options = std::fs::OpenOptions::new();
    if let Some(row) = rows.last()
        && let Ok(mut file) = options.create(true).append(true).open(path)
    {
        let _ = writeln!(file, "{row}");
    }
}

pub(crate) fn trace(event: &str, state: Option<WindowState>) {
    if crate::qa_mode() {
        if event == "bounds_changed" {
            LAST_CHANGE.store(wacore::time::now_millis(), Ordering::Relaxed);
        }
        record(event, placement(state));
    }
}

pub(crate) fn sample(event: &str, window: &Window) {
    if crate::qa_mode() {
        record(event, measure(window).unwrap_or_default());
    }
}

pub(crate) fn isolated() -> bool {
    let Ok(root) = std::env::current_dir() else {
        return false;
    };
    let keys = ["LOCALAPPDATA", "APPDATA", "USERPROFILE", "HOME"];
    root.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("velo-qa-"))
        && keys
            .into_iter()
            .chain(["TEMP", "TMP"])
            .all(|key| std::env::var_os(key).as_deref() == Some(root.as_os_str()))
}

fn placement(state: Option<WindowState>) -> Value {
    let Some(state) = state else {
        return Value::Null;
    };
    let bounds = state.bounds;
    json!({
        "x":f32::from(bounds.origin.x),"y":f32::from(bounds.origin.y),
        "width":f32::from(bounds.size.width),"height":f32::from(bounds.size.height),
        "maximized":state.maximized
    })
}

fn native(window: &Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(handle.hwnd.get() as HWND)
}

fn measure(window: &Window) -> Option<Value> {
    let hwnd = native(window)?;
    let mut rect = RECT::default();
    let scale = window.scale_factor();
    let viewport = window.viewport_size();
    // SAFETY: this is the current GPUI window and rect is writable.
    unsafe {
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return None;
        }
        let mut origin = POINT::default();
        let client = (ClientToScreen(hwnd, &mut origin) != 0)
            .then(|| json!({"x":origin.x as f32 / scale,"y":origin.y as f32 / scale}));
        Some(json!({
            "client_origin":client,"position_reference":"outer_frame",
            "size_reference":"client_viewport","units":"logical_pixels",
            "x":rect.left as f32 / scale,"y":rect.top as f32 / scale,
            "width":f32::from(viewport.width),"height":f32::from(viewport.height),
            "outer_width":(rect.right - rect.left) as f32 / scale,
            "outer_height":(rect.bottom - rect.top) as f32 / scale,
            "scale":scale,"maximized":IsZoomed(hwnd) != 0,
            "minimized":IsIconic(hwnd) != 0,"visible":IsWindowVisible(hwnd) != 0
        }))
    }
}

fn apply(window: &mut Window, action: &str) -> Option<()> {
    let hwnd = native(window)?;
    let mut words = action.split_ascii_whitespace();
    let verb = words.next()?;
    let scale = window.scale_factor();
    // SAFETY: hwnd belongs to the current test window. Posting avoids
    // re-entering the GPUI handler while updating its window.
    unsafe {
        match verb {
            "maximize" | "minimize" | "restore" => {
                let mode = match verb {
                    "maximize" => SW_MAXIMIZE,
                    "minimize" => SW_MINIMIZE,
                    _ => SW_RESTORE,
                };
                ShowWindowAsync(hwnd, mode);
            }
            "close" => {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            "move" | "resize" => {
                let a = words.next()?.parse::<i16>().ok()?;
                let b = words.next()?.parse::<i16>().ok()?;
                if verb == "resize" {
                    window.resize(size(px(f32::from(a)), px(f32::from(b))));
                } else {
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        (f32::from(a) * scale).round() as i32,
                        (f32::from(b) * scale).round() as i32,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                    );
                }
            }
            _ => return None,
        }
    }
    Some(())
}

pub(crate) async fn serve(
    handle: AnyWindowHandle,
    cx: &mut AsyncApp,
    loaded: Option<WindowState>,
    observed: Shared,
    control: QaControl,
    mut ui: Ui,
) {
    let _ = handle.update(cx, |_, window, _| sample("activated", window));
    while let Some(action) = smol::unblock(read_action).await {
        if let Some(raw) = action.strip_prefix("ui ") {
            let Ok(request) = serde_json::from_str::<Value>(raw) else {
                break;
            };
            let result = handle.update(cx, |_, window, cx| ui.run(&request, window, cx));
            let Ok(status) = result else {
                break;
            };
            crate::platform::sleep(Duration::from_millis(75)).await;
            let Ok(Some(reply)) = handle.update(cx, |_, window, cx| {
                let view = ui.view.upgrade()?;
                let mut reply = measure(window)?;
                reply["synthetic"] = json!(true);
                reply["revision"] = json!(option_env!("VELO_REV"));
                reply["qa_app"] = json!(true);
                reply["ui"] = view.read(cx).qa_snapshot(&ui.fault, cx);
                if !status.is_null() {
                    reply["error"] = status["error"].clone();
                }
                Some(reply)
            }) else {
                break;
            };
            if !smol::unblock(move || write_reply(reply)).await {
                break;
            }
            continue;
        }
        if matches!(action.as_str(), "tray_hide" | "tray_quit") {
            let message = if action == "tray_hide" {
                FromDaemon::HideWindow
            } else {
                FromDaemon::Quit
            };
            trace(&action, observed.get());
            if control.try_send(message).is_ok() {
                return;
            }
            trace("control_send_failed", None);
            return;
        }
        if action == "tray_open" {
            trace("tray_open", observed.get());
            if control.try_send(FromDaemon::ShowWindow).is_err() {
                break;
            }
            crate::platform::sleep(Duration::from_millis(100)).await;
        }
        if action == "quit" {
            trace("direct_quit", observed.get());
            break;
        }
        let mut changed = false;
        if !matches!(action.as_str(), "state" | "capture" | "tray_open") {
            let quick = action.starts_with("quick ");
            let verb = action.strip_prefix("quick ").unwrap_or(&action);
            record("action", json!(verb));
            let Ok(Some(before)) = handle.update(cx, |_, window, _| {
                let before = measure(window)?;
                apply(window, verb)?;
                Some(before)
            }) else {
                break;
            };
            if action == "close" {
                // Wait for native close. The parent verifies actual process exit.
                continue;
            }
            let mut previous = before.clone();
            let interval = if quick { 1 } else { 50 };
            for _ in 0..(2000 / interval) {
                crate::platform::sleep(Duration::from_millis(interval)).await;
                let Ok(Some(now)) = handle.update(cx, |_, window, _| measure(window)) else {
                    return;
                };
                let target = verb == "maximize";
                let remembered = observed.get().is_some_and(|s| s.maximized == target);
                let reached = now["maximized"] == target && remembered;
                if now != before && ((quick && reached) || (!quick && now == previous)) {
                    changed = true;
                    break;
                }
                previous = now;
            }
        }
        let Ok(Some(reply)) = handle.update(cx, |_, window, cx| {
            let mut state = measure(window)?;
            state["synthetic"] = json!(true);
            state["revision"] = json!(option_env!("VELO_REV"));
            state["loaded"] = placement(loaded);
            state["remembered"] = placement(observed.get());
            state["qa_app"] = json!(true);
            state["windows_startup"] = STARTUP.get()?.clone();
            state["observed_change"] = json!(changed);
            let last = LAST_CHANGE.load(Ordering::Relaxed);
            if last != 0 {
                state["since_change_ms"] = json!(wacore::time::now_millis() - last);
            }
            record("measured", state.clone());
            if action == "state" {
                let view = ui.view.upgrade()?;
                state["ui"] = view.read(cx).qa_snapshot(&ui.fault, cx);
            }
            if action == "capture" {
                capture(window, cx, &mut state);
            }
            Some(state)
        }) else {
            break;
        };
        if !smol::unblock(move || write_reply(reply)).await {
            break;
        }
    }
    // Same GUI exit as FromDaemon::Quit. No personal tray is contacted.
    cx.update(crate::platform::leave);
}
