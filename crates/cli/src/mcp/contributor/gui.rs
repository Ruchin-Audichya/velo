//! One private child per opt-in QA session. No desktop automation or paths
//! supplied by the client. Dropping the session also closes its test window.
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use serde_json::{Value, json};

use super::Result;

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
            self.worker = Some(Worker::start(None)?);
        }
        let worker = self.worker.as_mut().ok_or("window_unavailable")?;
        let response = worker.request(action);
        if response.is_err() {
            self.worker = None;
        }
        response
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
    fn start(root: Option<&std::path::Path>) -> std::result::Result<Self, &'static str> {
        let exe = std::env::current_exe()
            .map_err(|_| "cli_path_unavailable")?
            .with_file_name(format!("velo{}", std::env::consts::EXE_SUFFIX));
        let mut command = Command::new(exe);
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
}

impl Application {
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
        BufReader::new(file.take(256 * 1024))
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
                if let Some(root) = self.root.take() {
                    root.close().map_err(|_| "cleanup_failed")?;
                }
                Ok(json!({"reset":true}))
            }
            "launch_qa_app" | "reopen_window" | "restart_qa_app" => {
                if running && name == "restart_qa_app" {
                    self.stop("quit")?;
                }
                if self.root.is_none() {
                    let root = tempfile::Builder::new()
                        .prefix("velo-qa-")
                        .tempdir()
                        .map_err(|_| "profile_creation_failed")?;
                    self.root = Some(root);
                }
                let saved = self.saved()?;
                if self.worker.is_none() {
                    let root = self.root.as_ref().ok_or("missing_profile")?;
                    self.prior = self.timeline();
                    let path = root.path().join("qa-window.jsonl");
                    std::fs::File::create(path).map_err(|_| "trace_reset_failed")?;
                    self.worker = Some(Worker::start(Some(root.path()))?);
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
