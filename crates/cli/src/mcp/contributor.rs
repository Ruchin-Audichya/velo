//! Contributor sessions never construct a legacy tool or execute a CLI command.
//! The advertised catalog is also the dispatch allowlist.
use std::collections::VecDeque;
use std::process::ExitCode;

use serde_json::{Value, json};

use super::{PROTOCOL, ServeOptions, answer, failure, serve_stdio};

mod gui;
mod health;
mod layout;
mod prompts;
mod sandbox;
#[cfg(windows)]
mod tray;

#[cfg(not(windows))]
use gui::Application;
#[cfg(windows)]
use tray::Controller as Application;

type Result = std::result::Result<Value, &'static str>;

pub fn developer(options: &ServeOptions, live: bool) -> ExitCode {
    run(Profile::Developer(
        live.then(|| health::Probe::new(options)),
    ))
}

pub fn qa(layout: bool, gui: bool) -> ExitCode {
    run(Profile::Qa(sandbox::Session::new(layout, gui)))
}

pub fn qa_app() -> ExitCode {
    run(Profile::App(Application::default()))
}

enum Profile {
    App(Application),
    Developer(Option<health::Probe>),
    Qa(sandbox::Session),
}

impl Profile {
    fn name(&self) -> &'static str {
        match self {
            Self::Developer(_) => "developer",
            Self::Qa(_) | Self::App(_) => "qa",
        }
    }

    fn catalog(&self) -> Vec<Value> {
        let mut tools = Vec::new();
        let mut add = |name: &str, description: &str| {
            tools.push(json!({
                "name": name, "description": description,
                "inputSchema": {"type":"object","properties":{},"additionalProperties":false}
            }));
        };
        add("get_runtime_info", "Identify this CLI build and platform.");
        add("get_capabilities", "List enabled tools and isolation mode.");
        add("get_recent_errors", "Last 32 MCP session failures.");
        add("get_redacted_logs", "Last 32 MCP calls without arguments.");
        add(
            "run_mcp_self_test",
            "Check the local catalog and isolation.",
        );
        match self {
            Self::Developer(Some(_)) => {
                add("get_ipc_health", "Probe the running daemon read-only.");
                add("get_connection_health", "Read the connection phase only.");
                add("get_sync_diagnostics", "Check for history replay.");
                add("get_media_cache_stats", "Shared media cache size in bytes.");
            }
            Self::Developer(None) => {}
            Self::App(_) => {
                add("launch_qa_app", "Open Velo with offline test chats.");
                add("get_app_status", "Check if QA is running.");
                add("get_window_state", "Measure logical window bounds.");
                add("get_ui_state", "Read QA window and saved placement.");
                add("maximize_window", "Maximize the QA window.");
                add("minimize_window", "Minimize the QA window.");
                add("restore_window", "Restore the QA window.");
                add("close_window", "Request normal Windows close (X).");
                add("reopen_window", "Open again with the same QA profile.");
                add("quit_qa_app", "Call GUI quit handler without tray click.");
                add("restart_qa_app", "Restart with the same QA profile.");
                add("inspect_saved_window_state", "Read QA window.json on disk.");
                add("reset_qa_environment", "Discard QA process and data.");
                add("capture_test_screenshot", "Capture only the QA window.");
                add("start_qa_tray", "Show a separate Windows QA tray icon.");
                add("get_qa_tray_status", "Read tray and last menu action.");
                add("get_window_trace", "Read current and prior QA timelines.");
                tools.push(json!({
                    "name":"compare_window_launches",
                    "description":"With QA closed and placement saved, launch disposable copies with direct, normal and maximized Windows startup instructions. Compare startup and disk state. Does not invoke Explorer.",
                    "inputSchema":{"type":"object","additionalProperties":false,"properties":{}}
                }));
                tools.push(json!({
                    "name":"launch_qa_with_mode",
                    "description":"Launch the closed QA app with a Windows show mode. Uses this session's saved placement.",
                    "inputSchema":{"type":"object","additionalProperties":false,"required":["mode"],
                        "properties":{"mode":{"type":"string","enum":["direct","normal","maximized"]}}}
                }));
                tools.extend(gui::geometry_tools());
                tools.push(json!({
                    "name":"qa_tray_action",
                    "description":"Invoke the isolated tray handler. This is not a mouse click.",
                    "inputSchema":{"type":"object","required":["action"],
                        "additionalProperties":false,
                        "properties":{"action":{"type":"string","enum":["open","hide","quit"]}}}
                }));
                for (name, description) in [
                    ("test_window_restarts", "Toggle, delay, quit."),
                    ("test_save_order", "Toggle, delay, toggle back, quit."),
                ] {
                    tools.push(json!({
                        "name":name,
                        "description":format!("{description} Start the QA tray first. Reopens the same profile and compares saved and measured placement. Try 760, 800 and 840 ms. Check observed timings."),
                        "inputSchema":{"type":"object","required":["cycles","delay_ms"],
                            "additionalProperties":false,"properties":{
                                "cycles":{"type":"integer","minimum":1,"maximum":3},
                                "delay_ms":{"type":"integer","minimum":0,"maximum":1500}}}
                    }));
                }
            }
            Self::Qa(session) => {
                if session.layout {
                    add("inspect_layout", "Check 36 message row sizes in Velo.");
                }
                add("get_recording", "Read the replayable QA action list.");
                add("run_regression_suite", "Test download recovery.");
                add("get_test_state", "Inspect synthetic chats and media.");
                add("reset_test_state", "Restore the initial offline fixture.");
                add("simulate_download", "Try a synthetic media download.");
                if session.gui.is_some() {
                    add("get_ui_state", "Open or inspect the test window.");
                    if cfg!(windows) {
                        add("capture_test_screenshot", "Capture the QA window.");
                    }
                }
                tools.push(sandbox::replay_schema());
                if session.gui.is_some() {
                    tools.push(gui::schema());
                }
                tools.push(json!({
                    "name":"set_test_fault",
                    "description":"Set the simulated network or media fault.",
                    "inputSchema":{
                        "type":"object","additionalProperties":false,"required":["fault"],
                        "properties":{"fault":{"type":"string","enum":sandbox::FAULTS}}
                    }
                }));
            }
        }
        tools
    }

    fn execute(&mut self, name: &str, args: &Value) -> Result {
        match self {
            Self::Developer(Some(probe)) => probe.read(name),
            Self::Developer(None) => Err("live_access_disabled"),
            Self::App(app) => app.call(name, args),
            Self::Qa(session) => session.call(name, args),
        }
    }
}

fn run(mut profile: Profile) -> ExitCode {
    let tools = profile.catalog();
    let names: Vec<_> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    let mut history = VecDeque::new();
    let mut errors = VecDeque::new();
    let mut sequence = 0_u64;
    let mut negotiated = None;
    serve_stdio(|request| {
        let id = request.get("id")?;
        let params = &request["params"];
        if request["jsonrpc"] != "2.0" || !(id.is_string() || id.is_number()) {
            return Some(failure(&Value::Null, -32600, "invalid request"));
        }
        let method = request["method"].as_str();
        if negotiated.is_none() && !matches!(method, Some("initialize" | "ping")) {
            return Some(failure(id, -32002, "initialize this MCP session first"));
        }
        let protocol = negotiated.unwrap_or(PROTOCOL);
        let result = match method {
            Some("initialize") => {
                let selected = match params["protocolVersion"].as_str() {
                    Some("2025-06-18") => "2025-06-18",
                    Some("2025-03-26") => "2025-03-26",
                    None => return Some(failure(id, -32602, "missing protocolVersion")),
                    _ => PROTOCOL,
                };
                if negotiated.is_some() && protocol != selected {
                    return Some(failure(id, -32600, "restart to change protocol"));
                }
                negotiated = Some(selected);
                json!({
                    "protocolVersion":selected,"capabilities":{"tools":{},"prompts":{}},
                    "serverInfo":{"name":"velo-contributor","version":env!("CARGO_PKG_VERSION")},
                    "instructions":format!("Velo {} profile. No personal chat tools.", profile.name())
                })
            }
            Some("ping") => json!({}),
            Some("prompts/list") => prompts::list(),
            Some("prompts/get") => match prompts::get(params) {
                Some(prompt) => prompt,
                None => return Some(failure(id, -32602, "unknown prompt or invalid target")),
            },
            Some("tools/list") => json!({"tools":tools}),
            Some("tools/call") => {
                let name = params["name"].as_str().unwrap_or_default();
                if !names.contains(&name) {
                    return Some(failure(id, -32602, "tool unavailable in this profile"));
                }
                let empty = json!({});
                let args = params.get("arguments").unwrap_or(&empty);
                let expected = match name {
                    "move_window" | "resize_window" => 2,
                    "test_window_restarts" | "test_save_order" => 2,
                    "set_test_fault" | "replay_actions" => 1,
                    "perform_test_action" | "qa_tray_action" => 1,
                    "launch_qa_with_mode" => 1,
                    _ => 0,
                };
                if args.as_object().is_none_or(|obj| obj.len() != expected) {
                    return Some(failure(id, -32602, "invalid tool arguments"));
                }
                let outcome = match name {
                    "get_runtime_info" => Ok(json!({
                        "profile":profile.name(),"version":env!("CARGO_PKG_VERSION"),
                        "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
                        "debug":cfg!(debug_assertions),"protocol":protocol,
                        "revision":option_env!("VELO_REV")
                    })),
                    "get_capabilities" => Ok(json!({
                        "profile":profile.name(),"tools":names,
                        "live":matches!(profile, Profile::Developer(Some(_))),
                        "app":matches!(profile, Profile::App(_)),
                        "gui":names.contains(&"get_ui_state"),"personal_chats":false
                    })),
                    "get_recent_errors" => Ok(json!({"scope":"mcp_session","errors":errors})),
                    "get_redacted_logs" => Ok(json!({"scope":"mcp_session","calls":history})),
                    "run_mcp_self_test" => {
                        let safe = names.iter().enumerate().all(|(i, name)| {
                            !names[..i].contains(name)
                                && !matches!(*name, "send_message" | "mark_read" | "read_messages")
                        });
                        Ok(json!({"catalog_ok":safe,"tool_count":names.len()}))
                    }
                    _ => profile.execute(name, args),
                };
                sequence += 1;
                let entry = json!({"sequence":sequence,"tool":name,"error":outcome.as_ref().err()});
                if name == "reset_test_state" {
                    history.clear();
                    errors.clear();
                    sequence = 0;
                } else {
                    if outcome.is_err() {
                        append(&mut errors, entry.clone());
                    }
                    append(&mut history, entry);
                }
                let failed = outcome.is_err();
                let mut data = outcome.unwrap_or_else(|code| json!({"error":code}));
                if let Some(image) = data.get_mut("png") {
                    return Some(answer(
                        id,
                        json!({"content":[{
                            "type":"image","mimeType":"image/png","data":image.take()
                        }],"isError":false}),
                    ));
                }
                let mut result = json!({
                    "content":[{"type":"text","text":data.to_string()}],"isError":failed
                });
                if protocol == "2025-06-18" {
                    result["structuredContent"] = data;
                }
                result
            }
            _ => return Some(failure(id, -32601, "unknown method")),
        };
        Some(answer(id, result))
    })
}

fn append(log: &mut VecDeque<Value>, entry: Value) {
    if log.len() == 32 {
        log.pop_front();
    }
    log.push_back(entry);
}
