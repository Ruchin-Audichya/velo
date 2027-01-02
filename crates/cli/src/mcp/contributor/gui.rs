//! One private child per opt-in QA session. No desktop automation or paths
//! supplied by the client. Dropping the session also closes its test window.
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use serde_json::{Value, json};

use super::Result;

pub(in crate::mcp::contributor) mod explore;

const ACTIONS: [&str; 8] = [
    "loading",
    "connecting",
    "syncing",
    "chat",
    "toggle_reply",
    "narrow",
    "wide",
    "close",
];

pub(super) fn schema() -> Value {
    json!({
        "name":"perform_test_action",
        "description":"Change only the isolated GPUI preview. No personal account.",
        "inputSchema":{"type":"object","additionalProperties":false,"required":["action"],
            "properties":{"action":{"type":"string","enum":ACTIONS}}}
    })
}

#[derive(Default)]
pub(super) struct Bridge {
    worker: Option<Worker>,
}

impl Bridge {
    pub(super) fn call(&mut self, name: &str, args: &Value) -> Result {
        let action = match name {
            "get_ui_state" => "state",
            "capture_test_screenshot" if cfg!(windows) => "capture",
            "perform_test_action" => args["action"]
                .as_str()
                .filter(|action| ACTIONS.contains(action))
                .ok_or("unsupported_test_action")?,
            _ => return Err("unsupported_tool"),
        };
        if action == "close" {
            self.worker = None;
            return Ok(json!({"closed":true}));
        }
        if self.worker.is_none() {
            self.worker = Some(Worker::start(None, Launch::Direct)?);
        }
        let worker = self.worker.as_mut().ok_or("window_unavailable")?;
        let response = worker.request(action);
        if response.is_err() {
            self.worker = None;
        }
        response
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Launch {
    Direct,
    Normal,
    Maximized,
}

impl Launch {
    fn parse(mode: &Value) -> std::result::Result<Self, &'static str> {
        match mode.as_str() {
            Some("direct") => Ok(Self::Direct),
            Some("normal") => Ok(Self::Normal),
            Some("maximized") => Ok(Self::Maximized),
            _ => Err("invalid_launch_mode"),
        }
    }

    fn show(self) -> Option<u16> {
        match self {
            Self::Direct => None,
            Self::Normal => Some(1),
            Self::Maximized => Some(3),
        }
    }
}

struct Worker {
    child: Child,
    replies: Receiver<Value>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Worker {
    fn start(
        root: Option<&std::path::Path>,
        mode: Launch,
    ) -> std::result::Result<Self, &'static str> {
        let exe = std::env::current_exe()
            .map_err(|_| "cli_path_unavailable")?
            .with_file_name(format!("velo{}", std::env::consts::EXE_SUFFIX));
        let mut command = Command::new(exe);
        if let Some(show) = mode.show() {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt as _;
                command.show_window(show);
            }
            #[cfg(not(windows))]
            {
                let _ = show;
                return Err("windows_required");
            }
        }
        if let Some(root) = root {
            // Older preview builds must enter preview, never ordinary startup.
            command.args(["--qa-window", "--qa-app"]);
            command.current_dir(root);
            for key in ["LOCALAPPDATA", "APPDATA", "USERPROFILE", "HOME"] {
                command.env(key, root);
            }
            for key in ["TEMP", "TMP"] {
                command.env(key, root);
            }
            for key in ["VELO_ACCOUNT", "VELO_LOCAL_ACCOUNT", "VELO_SOCKET"] {
                command.env_remove(key);
            }
        } else {
            command.arg("--qa-window");
        }
        let child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "window_unavailable")?;
        let (tx, replies) = mpsc::sync_channel(1);
        let mut worker = Self { child, replies };
        let pipe = worker.child.stdout.take().ok_or("missing_window_pipe")?;
        std::thread::Builder::new()
            .spawn(move || {
                let mut reader = BufReader::new(pipe);
                loop {
                    let mut bytes = Vec::new();
                    let mut frame = reader.by_ref().take(8 * 1024 * 1024);
                    if frame.read_until(b'\n', &mut bytes).is_err() || !bytes.ends_with(b"\n") {
                        break;
                    }
                    let Ok(value) = serde_json::from_slice(&bytes) else {
                        break;
                    };
                    if tx.send(value).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_| "window_reader_failed")?;
        Ok(worker)
    }

    fn request(&mut self, action: &str) -> Result {
        let input = self.child.stdin.as_mut().ok_or("window_closed")?;
        writeln!(input, "{action}").map_err(|_| "window_closed")?;
        let reply = self
            .replies
            .recv_timeout(Duration::from_secs(12))
            .map_err(|_| "window_closed_or_timeout")?;
        if reply["synthetic"] != true || reply["revision"] != json!(option_env!("VELO_REV")) {
            return Err("window_build_mismatch");
        }
        if action == "capture" && !reply["png"].is_string() {
            return Err("capture_unavailable");
        }
        Ok(reply)
    }
}

pub(super) fn geometry_tools() -> [Value; 2] {
    [
        json!({
            "name":"move_window","description":"Move QA window to logical screen coordinates.",
            "inputSchema":{"type":"object","additionalProperties":false,"required":["x","y"],
                "properties":{"x":{"type":"integer","minimum":-16000,"maximum":16000},
                    "y":{"type":"integer","minimum":-16000,"maximum":16000}}}
        }),
        json!({
            "name":"resize_window","description":"Resize the window in logical pixels.",
            "inputSchema":{"type":"object","additionalProperties":false,"required":["width","height"],
                "properties":{"width":{"type":"integer","minimum":320,"maximum":3840},
                    "height":{"type":"integer","minimum":280,"maximum":2160}}}
        }),
    ]
}

// Drop the process before its profile. A normal restart retains the directory.
#[derive(Default)]
pub(super) struct Application {
    worker: Option<Worker>,
    root: Option<tempfile::TempDir>,
    prior: Vec<Value>,
    exploration: Box<explore::Session>,
}

impl Application {
    fn profile() -> std::result::Result<tempfile::TempDir, &'static str> {
        tempfile::Builder::new()
            .prefix("velo-qa-")
            .tempdir()
            .map_err(|_| "profile_creation_failed")
    }

    fn compare(&self) -> Result {
        let seed = self.saved()?;
        if !seed["maximized"].is_boolean() {
            return Err("save_qa_placement_first");
        }
        let mut runs = Vec::new();
        for mode in ["direct", "normal", "maximized"] {
            let root = Self::profile()?;
            let dir = root.path().join("velo");
            std::fs::create_dir(&dir).map_err(|_| "profile_creation_failed")?;
            let bytes = serde_json::to_vec(&seed).map_err(|_| "invalid_state")?;
            std::fs::write(dir.join("window.json"), bytes).map_err(|_| "seed_failed")?;
            let mut trial = Self {
                root: Some(root),
                ..Self::default()
            };
            let args = json!({"mode":mode});
            let opened = trial.call("launch_qa_with_mode", &args)?;
            std::thread::sleep(Duration::from_millis(1500));
            let after = trial.request("state")?;
            let saved = trial.saved()?;
            let exit = trial.stop("tray_quit")?;
            let expected = Launch::parse(&args["mode"])?.show();
            let startup = &opened["windows_startup"];
            let verified = startup["use_show_window"] == expected.is_some()
                && startup["show_window"] == json!(expected);
            let same = seed["maximized"] == after["maximized"];
            runs.push(json!({
                "mode":mode,"initial":opened,"after":after,"disk_before_quit":saved,
                "startup_instruction_verified":verified,
                "disk_changed_before_quit":saved != seed,
                "disk_changed_after_quit":exit["saved"] != seed,
                "disk_after_quit":exit["saved"],"maximized_matches_seed":same,
                "trace":trial.timeline()
            }));
        }
        Ok(json!({"baseline":seed,"runs":runs,"launcher":"CreateProcess"}))
    }

    #[cfg(windows)]
    pub(super) fn toggle(&mut self, maximize: bool, quick: bool) -> Result {
        let action = if maximize { "maximize" } else { "restore" };
        let response = if quick {
            self.request(&format!("quick {action}"))?
        } else {
            self.request(action)?
        };
        if response["maximized"] != maximize
            || response["observed_change"] != true
            || response["remembered"]["maximized"] != maximize
        {
            return Err("window_change_unconfirmed");
        }
        Ok(response)
    }

    fn timeline(&self) -> Vec<Value> {
        let Some(root) = &self.root else {
            return Vec::new();
        };
        let Ok(file) = std::fs::File::open(root.path().join("qa-window.jsonl")) else {
            return Vec::new();
        };
        BufReader::new(file.take(1024 * 1024))
            .lines()
            .map_while(std::result::Result::ok)
            .filter_map(|line| serde_json::from_str(&line).ok())
            .take(256)
            .collect()
    }

    #[cfg(windows)]
    pub(super) fn tray_action(&mut self, action: &str) -> Result {
        match (action, self.running()?) {
            ("open", false) => self.call("reopen_window", &Value::Null),
            ("open", true) => self.request("tray_open"),
            ("hide", true) => self.stop("tray_hide"),
            ("quit", true) => self.stop("tray_quit"),
            ("hide" | "quit", false) => Ok(json!({"already_closed":true})),
            _ => Err("invalid_tray_action"),
        }
    }

    fn saved(&self) -> Result {
        let Some(root) = &self.root else {
            return Ok(Value::Null);
        };
        let path = root.path().join("velo").join("window.json");
        match std::fs::File::open(path) {
            Ok(file) => {
                let reader = file.take(64 * 1024);
                serde_json::from_reader(reader).map_err(|_| "invalid_state")
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
            Err(_) => Err("state_unavailable"),
        }
    }

    fn running(&mut self) -> std::result::Result<bool, &'static str> {
        let Some(worker) = &mut self.worker else {
            return Ok(false);
        };
        let exit = worker.child.try_wait().map_err(|_| "wait_failed")?;
        if let Some(status) = exit.as_ref()
            && !status.success()
        {
            self.exploration.last_crash = Some(status.code());
        }
        if exit.is_some() {
            self.worker = None;
        }
        Ok(self.worker.is_some())
    }

    fn request(&mut self, action: &str) -> Result {
        let worker = self.worker.as_mut().ok_or("app_not_running")?;
        let response = worker.request(action).and_then(|reply| {
            if reply["qa_app"] == true {
                Ok(reply)
            } else {
                Err("qa_app_build_required")
            }
        });
        if response.is_err() {
            self.worker = None;
        }
        response
    }

    fn stop(&mut self, action: &str) -> Result {
        let worker = self.worker.as_mut().ok_or("app_not_running")?;
        let input = worker.child.stdin.as_mut().ok_or("window_closed")?;
        writeln!(input, "{action}").map_err(|_| "window_closed")?;
        for _ in 0..150 {
            if let Some(exit) = worker.child.try_wait().map_err(|_| "wait_failed")? {
                self.worker = None;
                if !exit.success() {
                    return Err("abnormal_exit");
                }
                return Ok(json!({"closed":true,"path":action,"saved":self.saved()?}));
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        Err("exit_timeout")
    }

    pub(super) fn call(&mut self, name: &str, args: &Value) -> Result {
        let running = self.running()?;
        if explore::supports(name) {
            return self.explore(name, args);
        }
        if running && matches!(name, "compare_window_launches" | "launch_qa_with_mode") {
            return Err("close_qa_app_first");
        }
        match name {
            "get_app_status" => Ok(json!({"running":running,"synthetic":true})),
            "get_window_trace" => {
                let current = self.timeline();
                Ok(json!({"previous":self.prior,"current":current,"limit_per_process":256}))
            }
            "inspect_saved_window_state" => Ok(json!({"saved":self.saved()?})),
            "reset_qa_environment" => {
                self.worker = None;
                self.prior.clear();
                *self.exploration = explore::Session::default();
                if let Some(root) = self.root.take() {
                    root.close().map_err(|_| "cleanup_failed")?;
                }
                Ok(json!({"reset":true}))
            }
            "compare_window_launches" => self.compare(),
            "launch_qa_app" | "reopen_window" | "restart_qa_app" | "launch_qa_with_mode" => {
                let mode = if name == "launch_qa_with_mode" {
                    Launch::parse(&args["mode"])?
                } else {
                    Launch::Direct
                };
                if running && name == "restart_qa_app" {
                    self.stop("quit")?;
                }
                if self.root.is_none() {
                    self.root = Some(Self::profile()?);
                }
                let saved = self.saved()?;
                if self.worker.is_none() {
                    let root = self.root.as_ref().ok_or("missing_profile")?;
                    self.prior = self.timeline();
                    let path = root.path().join("qa-window.jsonl");
                    std::fs::File::create(path).map_err(|_| "trace_reset_failed")?;
                    self.worker = Some(Worker::start(Some(root.path()), mode)?);
                }
                let mut result = self.request("state")?;
                result["saved_before_request"] = saved;
                Ok(result)
            }
            "close_window" => self.stop("close"),
            "quit_qa_app" => self.stop("quit"),
            "get_ui_state" | "get_window_state" => self.request("state"),
            "capture_test_screenshot" => self.request("capture"),
            "maximize_window" => self.request("maximize"),
            "minimize_window" => self.request("minimize"),
            "restore_window" => self.request("restore"),
            "move_window" | "resize_window" => {
                let number = |key: &str, min, max| {
                    args[key]
                        .as_i64()
                        .filter(|v| (min..=max).contains(v))
                        .ok_or("invalid_geometry")
                };
                let (action, a, b) = if name == "move_window" {
                    let x = number("x", -16000, 16000)?;
                    let y = number("y", -16000, 16000)?;
                    ("move", x, y)
                } else {
                    let width = number("width", 320, 3840)?;
                    let height = number("height", 280, 2160)?;
                    ("resize", width, height)
                };
                self.request(&format!("{action} {a} {b}"))
            }
            _ => Err("unsupported_tool"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_launches_set_a_windows_show_command() {
        assert_eq!(Launch::Direct.show(), None);
        assert_eq!(Launch::Normal.show(), Some(1));
        assert_eq!(Launch::Maximized.show(), Some(3));
        assert!(Launch::parse(&json!("hidden")).is_err());
        assert!(Launch::parse(&json!(1)).is_err());
    }

    #[test]
    fn comparison_requires_a_saved_qa_placement() {
        let mut app = Application::default();
        let result = app.call("compare_window_launches", &json!({}));
        assert_eq!(result, Err("save_qa_placement_first"));
        assert!(app.worker.is_none());
        assert!(app.root.is_none());
    }
}
