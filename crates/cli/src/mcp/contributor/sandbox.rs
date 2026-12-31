//! Process-local wire fixtures. No sockets, files, account handles or URLs.
//! Keep the CLI independent of the full session and GUI dependency graph.
use serde_json::{Value, json};
use velo_wire::{ChatDto, MediaDto, MessageDto};

use super::Result;

pub(super) const FAULTS: [&str; 3] = ["none", "offline", "download_failed"];

const LIMIT: usize = 64;

pub(super) fn replay_schema() -> Value {
    json!({
        "name":"replay_actions",
        "description":"Replay a recording in a fresh fixture without changing this session.",
        "inputSchema":{
            "type":"object","additionalProperties":false,"required":["actions"],
            "properties":{"actions":{"type":"array","minItems":1,"maxItems":LIMIT,
                "items":{"type":"string","enum":["none","offline","download_failed","download"]}
            }}
        }
    })
}

fn replay(actions: &Value) -> Result {
    let actions = actions.as_array().ok_or("invalid_actions")?;
    if !(1..=LIMIT).contains(&actions.len()) {
        return Err("invalid_action_count");
    }
    let mut session = Session::default();
    let mut steps = Vec::new();
    for action in actions {
        let result = if action == "download" {
            session.call("simulate_download", &json!({}))
        } else if FAULTS.iter().any(|fault| action.as_str() == Some(*fault)) {
            session.call("set_test_fault", &json!({"fault":action}))?;
            Ok(Value::Null)
        } else {
            return Err("unsupported_replay_action");
        };
        steps.push(json!({
            "action":action,"error":result.err(),"downloaded":session.downloaded
        }));
    }
    Ok(json!({"steps":steps,"state":session.snapshot()}))
}

fn regression() -> Result {
    let mut cases = Vec::new();
    for fault in ["offline", "download_failed"] {
        let actions = json!([fault, "download", "none", "download", fault, "download"]);
        let report = replay(&actions)?;
        let steps = &report["steps"];
        let passed = steps[1]["error"] == fault
            && steps[1]["downloaded"] == false
            && steps[3]["error"].is_null()
            && steps[3]["downloaded"] == true
            && steps[5]["error"].is_null()
            && steps[5]["downloaded"] == true;
        cases.push(json!({"scenario":fault,"passed":passed,"actions":actions,"steps":steps}));
    }
    let passed = cases.iter().all(|case| case["passed"] == true);
    Ok(json!({"scope":"simulated_downloads","passed":passed,"cases":cases}))
}

#[derive(Default)]
pub(super) struct Session {
    pub(super) gui: Option<super::gui::Bridge>,
    pub(super) layout: bool,
    recording: Vec<&'static str>,
    fault: Option<&'static str>,
    downloaded: bool,
}

impl Session {
    pub(super) fn new(layout: bool, gui: bool) -> Self {
        Self {
            layout,
            gui: gui.then(super::gui::Bridge::default),
            ..Default::default()
        }
    }

    pub(super) fn call(&mut self, name: &str, args: &Value) -> Result {
        match name {
            "get_test_state" => {}
            "reset_test_state" => *self = Self::new(self.layout, self.gui.is_some()),
            "get_ui_state" | "perform_test_action" | "capture_test_screenshot" => {
                return self.gui.as_mut().ok_or("gui_disabled")?.call(name, args);
            }
            "inspect_layout" if self.layout => return super::layout::inspect(),
            "get_recording" => return Ok(json!({"actions":self.recording})),
            "replay_actions" => return replay(&args["actions"]),
            "run_regression_suite" => return regression(),
            "set_test_fault" => {
                let fault = FAULTS
                    .into_iter()
                    .find(|fault| args["fault"].as_str() == Some(*fault))
                    .ok_or("invalid_fault")?;
                self.record(fault)?;
                self.fault = (fault != "none").then_some(fault);
            }
            "simulate_download" => {
                self.record("download")?;
                if !self.downloaded
                    && let Some(fault) = self.fault
                {
                    return Err(fault);
                }
                self.downloaded = true;
            }
            _ => return Err("unsupported_tool"),
        }
        Ok(self.snapshot())
    }

    fn record(&mut self, action: &'static str) -> std::result::Result<(), &'static str> {
        if self.recording.len() == LIMIT {
            return Err("recording_full_reset_required");
        }
        self.recording.push(action);
        Ok(())
    }

    fn snapshot(&self) -> Value {
        let peer = "peer@qa.invalid";
        let group = "group@qa.invalid";
        let timestamp_ms = 1_700_000_000_000;
        let caption = "Sample image";
        let chats = [
            ChatDto {
                jid: peer.into(),
                name: "QA peer".into(),
                unread_count: 1,
                last_message_ts: Some(timestamp_ms),
                last_message_preview: Some(caption.into()),
                ..Default::default()
            },
            ChatDto {
                jid: group.into(),
                name: "Empty QA group".into(),
                is_group: true,
                ..Default::default()
            },
        ];
        let messages = [
            MessageDto {
                id: "fixture-1".into(),
                chat_jid: peer.into(),
                sender_jid: "self@qa.invalid".into(),
                from_me: true,
                timestamp_ms: timestamp_ms - 1000,
                text: Some("Hello from QA".into()),
                kind: "text".into(),
                status: "read".into(),
                ..Default::default()
            },
            MessageDto {
                id: "fixture-2".into(),
                chat_jid: peer.into(),
                sender_jid: peer.into(),
                timestamp_ms,
                text: Some(caption.into()),
                kind: "image".into(),
                status: "delivered".into(),
                media: Some(MediaDto {
                    filename: Some("fixture.png".into()),
                    mime_type: "image/png".into(),
                    is_downloaded: self.downloaded,
                    ..Default::default()
                }),
                ..Default::default()
            },
        ];
        json!({
            "synthetic":true,"account":"self@qa.invalid",
            "chats":chats,"messages":messages,"fault":self.fault.unwrap_or("none")
        })
    }
}
