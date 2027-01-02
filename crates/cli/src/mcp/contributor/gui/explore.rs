//! One allowlist for tool discovery, live operations and portable recordings.
//! The GUI accepts a JSON line over its private pipe, never a shell command.
use std::collections::VecDeque;

use serde_json::{Value, json};

use super::{Application, Result};

const LIMIT: usize = 32;
#[rustfmt::skip]
const ACTIONS: &[(&str, &str, &str)] = &[
    ("navigate_to", "id", "Open settings, a tab or a QA chat by ID."),
    ("click_element", "id", "Invoke a semantic control from get_ui_tree. No physical click."),
    ("type_text", "text", "Replace the QA draft. Use dummy text only. Recorded in memory."),
    ("press_key", "key", "Dispatch escape, tab, up, down, left or right to the QA window."),
    ("scroll_view", "direction", "Scroll the timeline up, down, top or bottom."),
    ("drag_element", "percent", "Move the timeline to a row percentage (0-100). Semantic scroll only."),
    ("select_message", "id", "Toggle selection of a message in the current chat."),
    ("open_context_menu", "", "Invoke the production keyboard message menu."),
    ("simulate_send", "", "Append the current draft to the dummy chat without a network request."),
    ("simulate_download", "", "Simulate loading the QA document in the media scenario."),
    ("load_scenario", "scenario", "Open personal, group, unread, large_history, unicode, empty, archived, long_messages or media."),
    ("set_test_fault", "fault", "Inject offline, send_failed, download_failed or none into this QA session."),
];
#[rustfmt::skip]
const READS: &[(&str, &str, &str)] = &[
    ("get_ui_tree", "", "Semantic targets and measured timeline rows. Verify visibility with a screenshot."),
    ("find_element", "query", "Search available QA targets by ID or label."),
    ("inspect_element", "id", "Read one semantic target."),
    ("wait_for_ui", "target", "Check up to 20 times for a screen, selected chat, tab or control ID."),
    ("compare_ui_states", "", "Compare the last two observed UI summaries."),
    ("get_recording", "", "Return replayable semantic actions, including synthetic draft text."),
    ("clear_recording", "", "Clear the action history without closing the QA app."),
    ("get_qa_logs", "", "Last 32 semantic requests, excluding input arguments."),
    ("get_recent_crashes", "", "Last observed abnormal QA child exit, if any."),
    ("get_qa_preferences", "", "Read isolated placement and the open settings page."),
    ("collect_bug_evidence", "", "Collect revision, UI state, observations and redacted action history."),
    ("run_regression_suite", "", "Exercise chat, draft, selection, settings, offline and recovery in a disposable app."),
];

fn action(name: &str) -> Option<&'static str> {
    ACTIONS.iter().find(|a| a.0 == name).map(|a| a.1)
}

pub(super) fn supports(name: &str) -> bool {
    action(name).is_some() || READS.iter().any(|a| a.0 == name) || name == "replay_actions"
}

pub(in crate::mcp::contributor) fn catalog() -> Vec<Value> {
    let mut tools = Vec::new();
    for &(name, key, description) in ACTIONS.iter().chain(READS) {
        let mut schema = json!({"type":"object","properties":{},"additionalProperties":false});
        if !key.is_empty() {
            schema["required"] = json!([key]);
            schema["properties"][key] = json!({"type":"string","maxLength":512});
        }
        tools.push(json!({"name":name,"description":description,"inputSchema":schema}));
    }
    tools.push(json!({
        "name":"replay_actions",
        "description":"Replay up to 32 recorded semantic actions in a new temporary QA profile.",
        "inputSchema":{"type":"object","additionalProperties":false,"required":["actions"],
            "properties":{"actions":{"type":"array","minItems":1,"maxItems":LIMIT,
                "items":{"type":"object","additionalProperties":false,"required":["tool","value"],
                    "properties":{"tool":{"type":"string"},"value":{"type":"string","maxLength":512}}}}}}
    }));
    tools
}

#[derive(Default)]
pub(super) struct Session {
    actions: Vec<Value>,
    log: VecDeque<Value>,
    pub(super) last_crash: Option<Option<i32>>,
    truncated: bool,
}

fn validate(name: &str, value: &str) -> Result {
    let key = action(name).ok_or("unsupported_replay_tool")?;
    if value.len() > 512 || (key.is_empty() && !value.is_empty()) {
        return Err("invalid_value");
    }
    if !key.is_empty() && value.is_empty() && name != "type_text" {
        return Err("missing_value");
    }
    Ok(json!({"tool":name,"value":value}))
}

fn summarize(reply: &Value) -> Value {
    let ui = &reply["ui"];
    json!({
        "screen":ui["screen"],"section":ui["section"],"chat":ui["selected_chat"],
        "messages":ui["message_count"],"selected":ui["selected_messages"],
        "draft_chars":ui["draft_chars"],"connected":ui["connected"],"fault":ui["fault"],
        "document_loaded":ui["document_loaded"],"error":reply["error"],
        "follow_system":ui["follow_system"],
        "top":ui["timeline"]["top"],"menu_open":ui["menu_open"]
    })
}

impl Application {
    fn ui(&mut self, command: &Value) -> Result {
        let reply = self.request(&format!("ui {command}"))?;
        if self.exploration.log.len() == LIMIT {
            self.exploration.log.pop_front();
        }
        let summary = summarize(&reply);
        self.exploration.log.push_back(json!({
            "tool":command["tool"],"result":summary
        }));
        Ok(reply)
    }

    fn inspect(&mut self) -> Result {
        self.ui(&json!({"tool":"inspect","value":""}))
    }

    fn perform(&mut self, command: Value) -> Result {
        let reply = self.ui(&command)?;
        if reply["error"].is_string() {
            return Err("action_rejected_check_get_qa_logs");
        }
        if self.exploration.actions.len() < LIMIT {
            self.exploration.actions.push(command);
        } else {
            self.exploration.truncated = true;
        }
        Ok(reply)
    }

    fn replay(actions: &Value) -> Result {
        let steps = actions.as_array().ok_or("invalid_recording")?;
        if !(1..=LIMIT).contains(&steps.len()) {
            return Err("invalid_recording_length");
        }
        let mut validated = Vec::new();
        for step in steps {
            if step.as_object().is_none_or(|obj| obj.len() != 2) {
                return Err("invalid_step");
            }
            let name = step["tool"].as_str().ok_or("invalid_step")?;
            let value = step["value"].as_str().ok_or("invalid_step")?;
            validated.push(validate(name, value)?);
        }
        let mut trial = Self::default();
        trial.call("launch_qa_app", &Value::Null)?;
        let mut results = Vec::new();
        for command in validated {
            let response = trial.ui(&command)?;
            results.push(summarize(&response));
            if response["error"].is_string() {
                break;
            }
        }
        let final_state = trial.inspect()?;
        trial.stop("quit")?;
        Ok(json!({
            "revision":option_env!("VELO_REV"),"steps":results,"requested":steps.len(),
            "final":final_state,"scope":"disposable_qa_ui"
        }))
    }

    fn suite() -> Result {
        let mut report = Self::replay(&json!([
            {"tool":"load_scenario","value":"personal"},
            {"tool":"type_text","value":"Offline QA"},
            {"tool":"simulate_send","value":""},
            {"tool":"select_message","value":"qa-0-0"},
            {"tool":"select_message","value":"qa-0-0"},
            {"tool":"navigate_to","value":"appearance"},
            {"tool":"navigate_to","value":"close_settings"},
            {"tool":"set_test_fault","value":"offline"},
            {"tool":"set_test_fault","value":"none"},
            {"tool":"load_scenario","value":"media"},
            {"tool":"set_test_fault","value":"download_failed"},
            {"tool":"simulate_download","value":""},
            {"tool":"set_test_fault","value":"none"},
            {"tool":"simulate_download","value":""}
        ]))?;
        let s = &report["steps"];
        let passed = s[1]["draft_chars"] == 10
            && s[2]["messages"] == 2
            && s[3]["selected"] == 1
            && s[4]["selected"] == 0
            && s[5]["section"] == "appearance"
            && s[6]["screen"] == "chats"
            && s[7]["connected"] == false
            && s[8]["connected"] == true
            && s[11]["fault"] == "download_failed"
            && s[11]["document_loaded"] == false
            && s[13]["document_loaded"] == true
            && s[13]["error"].is_null();
        report["passed"] = json!(passed);
        Ok(report)
    }

    pub(super) fn explore(&mut self, name: &str, args: &Value) -> Result {
        if let Some(key) = action(name) {
            let value = if key.is_empty() {
                ""
            } else {
                args[key].as_str().ok_or("missing_value")?
            };
            let command = validate(name, value)?;
            return self.perform(command);
        }
        match name {
            "get_ui_tree" => self.inspect(),
            "compare_ui_states" => {
                let mut events = self.exploration.log.iter().rev();
                let after = &events.next().ok_or("need_two_observations")?["result"];
                let before = &events.next().ok_or("need_two_observations")?["result"];
                Ok(json!({"before":before,"after":after,"changed":before != after}))
            }
            "get_recording" => Ok(json!({
                "actions":self.exploration.actions,"truncated":self.exploration.truncated,
                "scope":"semantic_actions","revision":option_env!("VELO_REV")
            })),
            "clear_recording" => {
                self.exploration.actions.clear();
                self.exploration.truncated = false;
                Ok(json!({"cleared":true}))
            }
            "get_qa_logs" => Ok(json!({"actions":self.exploration.log})),
            "get_recent_crashes" => Ok(json!({
                "observed":self.exploration.last_crash.is_some(),
                "exit_code":self.exploration.last_crash
            })),
            "replay_actions" => Self::replay(&args["actions"]),
            "run_regression_suite" => Self::suite(),
            "get_qa_preferences" | "collect_bug_evidence" => {
                let saved = self.saved()?;
                let current = if self.worker.is_some() {
                    self.inspect()?
                } else {
                    Value::Null
                };
                if name == "get_qa_preferences" {
                    return Ok(
                        json!({"window":saved,"follow_system":current["ui"]["follow_system"]}),
                    );
                }
                Ok(json!({
                    "revision":option_env!("VELO_REV"),"platform":std::env::consts::OS,
                    "saved":saved,"current":current,"actions":self.exploration.log,
                    "trace":self.timeline(),"abnormal_exit":self.exploration.last_crash
                }))
            }
            "find_element" | "inspect_element" | "wait_for_ui" => {
                let key = match name {
                    "find_element" => "query",
                    "inspect_element" => "id",
                    _ => "target",
                };
                let value = args[key].as_str().ok_or("missing_target")?;
                if value.is_empty() || value.len() > 128 {
                    return Err("invalid_target");
                }
                for _ in 0..20 {
                    let snapshot = self.inspect()?;
                    let ui = &snapshot["ui"];
                    let controls = ui["controls"].as_array().ok_or("missing_controls")?;
                    let query = value.to_lowercase();
                    let found: Vec<_> = controls
                        .iter()
                        .filter(|c| {
                            let matches = c.to_string().to_lowercase().contains(&query);
                            c["id"] == value || (name == "find_element" && matches)
                        })
                        .collect();
                    if name != "wait_for_ui" {
                        return Ok(json!({"matches":found,"source":"semantic_controls"}));
                    }
                    let ready = match value {
                        "settings" | "chats" => ui["screen"] == value,
                        "appearance" | "general" | "shortcuts" => ui["section"] == value,
                        id if id.ends_with("@qa.invalid") => ui["selected_chat"] == id,
                        _ => !found.is_empty(),
                    };
                    if ready {
                        return Ok(snapshot);
                    }
                }
                Err("ui_timeout")
            }
            _ => Err("unsupported_tool"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_cannot_cross_the_action_boundary() {
        for name in ["send_message", "restart_qa_app", "replay_actions", "quit"] {
            assert!(validate(name, "").is_err());
        }
        assert!(validate("type_text", &"x".repeat(513)).is_err());
        assert!(validate("press_key", "escape").is_ok());
    }
}
