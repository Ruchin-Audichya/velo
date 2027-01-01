//! Exercise the installed protocol surface without starting a daemon.
use std::io::Write as _;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn server(profile: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_velo-cli"));
    command
        .env_remove("VELO_ACCOUNT")
        .env_remove("VELO_LOCAL_ACCOUNT")
        .env("VELO_SOCKET", "unused-qa-socket")
        .args(["mcp", "--serve", "--profile", profile]);
    command
}

#[test]
fn full_app_requires_exclusive_offline_qa() {
    for flag in ["--live", "--layout", "--gui"] {
        let result = server("qa").args(["--app", flag]).output().unwrap();
        assert_eq!(result.status.code(), Some(2));
    }
    let result = server("developer").arg("--app").output().unwrap();
    assert_eq!(result.status.code(), Some(2));
}

fn exchange(profile: &str, calls: &[(&str, Value)]) -> Vec<Value> {
    let mut child = server(profile)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let init = json!({
        "jsonrpc":"2.0","id":0,"method":"initialize",
        "params":{"protocolVersion":"2025-06-18"}
    });
    writeln!(input, "{init}").unwrap();
    for (index, (name, args)) in calls.iter().enumerate() {
        let request = json!({
            "jsonrpc":"2.0","id":index+1,"method":"tools/call",
            "params":{"name":name,"arguments":args}
        });
        writeln!(input, "{request}").unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let frames: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(frames.len(), calls.len() + 1);
    assert_eq!(frames[0]["result"]["protocolVersion"], "2025-06-18");
    frames
}

#[test]
fn contributor_protocol_is_pinned_until_restart() {
    let mut child = server("qa")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let requests = [
        json!({"id":1,"method":"tools/list"}),
        json!({"id":2,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        json!({"id":3,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}),
        json!({"id":4,"method":"tools/call","params":{"name":"get_runtime_info"}}),
        json!({"id":5,"method":"tools/call","params":{"name":"get_ui_state"}}),
    ];
    for mut request in requests {
        request["jsonrpc"] = json!("2.0");
        writeln!(input, "{request}").unwrap();
    }
    drop(input);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let replies: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies[0]["error"]["code"], -32002);
    assert_eq!(replies[2]["error"]["code"], -32600);
    let runtime = &replies[3]["result"]["structuredContent"];
    assert_eq!(runtime["protocol"], "2025-06-18");
    assert_eq!(runtime["revision"], json!(option_env!("VELO_REV")));
    assert_eq!(replies[4]["error"]["code"], -32602);
}

#[test]
fn replay_and_regression_checks_do_not_change_the_original_recording() {
    let actions = json!(["offline", "download", "none", "download"]);
    let frames = exchange(
        "qa",
        &[
            ("set_test_fault", json!({"fault":"download_failed"})),
            ("simulate_download", json!({})),
            ("replay_actions", json!({"actions":actions})),
            ("run_regression_suite", json!({})),
            ("get_recording", json!({})),
            ("get_test_state", json!({})),
            ("replay_actions", json!({"actions":["send_message"]})),
            ("inspect_layout", json!({})),
            ("reset_test_state", json!({})),
            ("get_recording", json!({})),
        ],
    );
    let data = |index: usize| &frames[index]["result"]["structuredContent"];
    assert_eq!(data(3)["steps"][1]["error"], "offline");
    assert_eq!(data(3)["steps"][3]["downloaded"], true);
    assert_eq!(data(4)["passed"], true);
    assert_eq!(data(5)["actions"], json!(["download_failed", "download"]));
    assert_eq!(data(6)["fault"], "download_failed");
    assert_eq!(data(7)["error"], "unsupported_replay_action");
    assert_eq!(frames[8]["error"]["code"], -32602);
    assert_eq!(data(10)["actions"], json!([]));
}

#[test]
fn contributor_profiles_refuse_personal_tools_even_by_direct_call() {
    for profile in ["developer", "qa"] {
        let frames = exchange(
            profile,
            &[
                ("read_messages", json!({})),
                ("send_message", json!({})),
                ("mark_read", json!({})),
                ("get_connection_health", json!({})),
                ("get_runtime_info", json!({"path":"private"})),
            ],
        );
        for frame in &frames[1..] {
            assert_eq!(frame["error"]["code"], -32602);
        }
    }
    assert!(!server("qa").arg("--live").status().unwrap().success());
    assert!(!server("typo").status().unwrap().success());
}

#[test]
fn synthetic_download_failure_recovery_and_reset() {
    let frames = exchange(
        "qa",
        &[
            ("get_test_state", json!({})),
            ("set_test_fault", json!({"fault":"offline"})),
            ("simulate_download", json!({})),
            ("get_recent_errors", json!({})),
            ("set_test_fault", json!({"fault":"none"})),
            ("simulate_download", json!({})),
            ("reset_test_state", json!({})),
            ("get_recent_errors", json!({})),
        ],
    );
    let data = |index: usize| &frames[index]["result"]["structuredContent"];
    assert_eq!(data(1)["synthetic"], true);
    assert_eq!(data(1)["messages"][1]["media"]["is_downloaded"], false);
    assert_eq!(frames[3]["result"]["isError"], true);
    assert_eq!(data(4)["errors"][0]["error"], "offline");
    assert_eq!(data(6)["messages"][1]["media"]["is_downloaded"], true);
    assert_eq!(data(7), data(1));
    assert_eq!(data(8)["errors"], json!([]));
}
