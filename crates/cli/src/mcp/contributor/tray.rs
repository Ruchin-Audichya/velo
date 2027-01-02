//! An isolated tray host for the lifetime of one Windows MCP connection.
//! This process owns only its private GUI child, never a personal daemon.
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use serde_json::{Value, json};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use super::Result;
use super::gui::Application;

type Request = (String, Value, Sender<Result>);

#[derive(Default)]
pub(super) struct Controller {
    host: Option<(Sender<Request>, std::thread::JoinHandle<()>)>,
}

impl Drop for Controller {
    fn drop(&mut self) {
        if let Some((tx, thread)) = self.host.take() {
            drop(tx);
            let _ = thread.join();
        }
    }
}

impl Controller {
    pub(super) fn call(&mut self, name: &str, args: &Value) -> Result {
        if self.host.is_none() {
            let (tx, rx) = mpsc::channel();
            let thread = std::thread::Builder::new()
                .spawn(move || run(rx))
                .map_err(|_| "tray_thread_failed")?;
            self.host = Some((tx, thread));
        }
        let (tx, _) = self.host.as_ref().ok_or("tray_unavailable")?;
        let (reply, result) = mpsc::channel();
        tx.send((name.to_owned(), args.clone(), reply))
            .map_err(|_| "tray_unavailable")?;
        result
            .recv_timeout(Duration::from_secs(100))
            .map_err(|_| "tray_timeout")?
    }
}

fn icon() -> std::result::Result<TrayIcon, &'static str> {
    let menu = Menu::new();
    for (id, title) in [
        ("open", "Open Velo QA"),
        ("hide", "Hide Velo QA"),
        ("quit", "Quit Velo QA"),
    ] {
        let item = MenuItem::with_id(id, title, true, None);
        menu.append(&item).map_err(|_| "tray_menu_failed")?;
    }
    let rgba = [30, 150, 220, 255].repeat(16 * 16);
    let image = Icon::from_rgba(rgba, 16, 16).map_err(|_| "tray_image_failed")?;
    TrayIconBuilder::new()
        .with_id("velo-qa")
        .with_tooltip("Velo QA | Dummy account")
        .with_menu(Box::new(menu))
        .with_icon(image)
        .build()
        .map_err(|_| "tray_creation_failed")
}

#[derive(Default)]
struct Host {
    gui: Application,
    tray: Option<TrayIcon>,
    last: Value,
}

impl Host {
    fn dispatch(&mut self, source: &str, action: &str) -> Result {
        if self.tray.is_none() {
            return Err("start_qa_tray_first");
        }
        let result = self.gui.tray_action(action);
        self.last = json!({"source":source,"action":action,"error":result.as_ref().err()});
        if action == "quit" && result.is_ok() {
            self.tray = None;
        }
        result
    }

    fn call(&mut self, name: &str, args: &Value) -> Result {
        match name {
            "start_qa_tray" | "get_qa_tray_status" => {
                if name == "start_qa_tray" && self.tray.is_none() {
                    self.tray = Some(icon()?);
                }
                let app = self.gui.call("get_app_status", &Value::Null)?;
                Ok(json!({"active":self.tray.is_some(),"last":self.last,"app":app}))
            }
            "qa_tray_action" => {
                let action = args["action"].as_str().ok_or("invalid_action")?;
                self.dispatch("mcp", action)
            }
            "test_window_restarts" => self.cycles(args, false),
            "test_save_order" => self.cycles(args, true),
            "reset_qa_environment" => {
                self.tray = None;
                self.last = Value::Null;
                self.gui.call(name, args)
            }
            _ => self.gui.call(name, args),
        }
    }

    fn cycles(&mut self, args: &Value, reverse: bool) -> Result {
        let count = args["cycles"].as_u64().filter(|n| (1..=3).contains(n));
        let delay = args["delay_ms"].as_u64().filter(|n| *n <= 1500);
        let (Some(count), Some(delay)) = (count, delay) else {
            return Err("invalid_cycle_parameters");
        };
        let mut runs = Vec::new();
        let mut initial = self.dispatch("test", "open")?;
        for _ in 0..count {
            if initial["minimized"] == true {
                return Err("restore_before_test");
            }
            let quick = delay < 150;
            let first = self.gui.toggle(initial["maximized"] == false, quick)?;
            let age = first["since_change_ms"].as_u64().ok_or("no_bounds_event")?;
            std::thread::sleep(Duration::from_millis(delay.saturating_sub(age)));
            let before = if reverse {
                self.gui.toggle(first["maximized"] == false, true)?
            } else {
                first.clone()
            };
            let maximize = before["maximized"] == true;
            let exit = self.dispatch("test", "quit")?;
            let trace = self.gui.call("get_window_trace", &Value::Null)?;
            self.tray = Some(icon()?);
            let opened = self.dispatch("test", "open")?;
            std::thread::sleep(Duration::from_millis(950));
            let after = self.gui.call("get_window_state", &Value::Null)?;
            let disk = self.gui.call("inspect_saved_window_state", &Value::Null)?;
            let matches = exit["saved"]["maximized"] == maximize
                && opened["loaded"]["maximized"] == maximize
                && opened["maximized"] == maximize
                && after["maximized"] == maximize
                && disk["saved"]["maximized"] == maximize;
            let geometry = ["x", "y", "width", "height"].iter().all(|key| {
                before[*key]
                    .as_f64()
                    .zip(after[*key].as_f64())
                    .is_some_and(|(a, b)| (a - b).abs() <= 1.0)
            });
            let events = trace["current"].as_array().ok_or("missing_trace")?;
            let timestamp = |event: &str| {
                events
                    .iter()
                    .rev()
                    .find(|row| row["event"] == event)
                    .and_then(|row| row["ms"].as_i64())
            };
            let elapsed = timestamp("tray_quit")
                .zip(timestamp("bounds_changed"))
                .map(|(end, start)| end - start);
            let cutoff = events
                .iter()
                .rposition(|row| row["event"] == "measured")
                .unwrap_or(0);
            let changes = events[..cutoff]
                .iter()
                .rev()
                .filter(|row| row["event"] == "bounds_changed")
                .filter_map(|row| row["ms"].as_i64())
                .take(2)
                .collect::<Vec<_>>();
            let gap = match changes.as_slice() {
                [last, prior] if reverse => Some(last - prior),
                _ => None,
            };
            let actual = if reverse { gap } else { elapsed };
            let under_100 = actual.map(|ms| (0..100).contains(&ms));
            runs.push(json!({
                "delay_observed_ms":actual,"under_100_ms":under_100,
                "first_change":first,"before":before,"saved_at_exit":exit["saved"],
                "last_two_bounds_gap_ms":gap,
                "geometry_matches_within_1px":geometry,"opening":opened,
                "quit_after_bounds_ms":elapsed,"loaded":opened["loaded"],
                "after":after,"saved_after_startup":disk["saved"],"maximized_matches":matches
            }));
            initial = after;
            if !matches || !geometry {
                break;
            }
        }
        Ok(json!({"requested_delay_ms":delay,"requested_cycles":count,"runs":runs}))
    }
}

fn run(rx: Receiver<Request>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
    };

    let mut host = Host::default();
    loop {
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok((name, args, tx)) => {
                let _ = tx.send(host.call(&name, &args));
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        // SAFETY: dispatch only messages queued on this tray's owner thread.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            let _ = host.dispatch("menu", event.id.as_ref());
        }
    }
}
