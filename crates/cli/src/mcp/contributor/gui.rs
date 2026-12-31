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
            self.worker = Some(Worker::start()?);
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
    fn start() -> std::result::Result<Self, &'static str> {
        let exe = std::env::current_exe()
            .map_err(|_| "cli_path_unavailable")?
            .with_file_name(format!("velo{}", std::env::consts::EXE_SUFFIX));
        let child = Command::new(exe)
            .arg("--qa-window")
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
