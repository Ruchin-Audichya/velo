//! Windows QA controller. Only the handle returned by our own open_window
//! is accepted. The parent owns the profile across child process restarts.
use std::time::Duration;

use gpui::{AnyWindowHandle, AsyncApp, Window, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::{Value, json};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, PostMessageW, SW_MAXIMIZE, SW_MINIMIZE,
    SW_RESTORE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindowAsync, WM_CLOSE,
};

use crate::platform::window_state::{Shared, WindowState};
use crate::qa_window::{capture, read_action, write_reply};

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
        Some(json!({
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
) {
    while let Some(action) = smol::unblock(read_action).await {
        if action == "quit" {
            break;
        }
        let mut changed = false;
        if !matches!(action.as_str(), "state" | "capture") {
            let Ok(Some(before)) = handle.update(cx, |_, window, _| {
                let before = measure(window)?;
                apply(window, &action)?;
                Some(before)
            }) else {
                break;
            };
            if action == "close" {
                // Wait for native close. The parent verifies actual process exit.
                continue;
            }
            let mut previous = before.clone();
            for _ in 0..40 {
                crate::platform::sleep(Duration::from_millis(50)).await;
                let Ok(Some(now)) = handle.update(cx, |_, window, _| measure(window)) else {
                    return;
                };
                if now != before && now == previous {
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
            state["observed_change"] = json!(changed);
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
