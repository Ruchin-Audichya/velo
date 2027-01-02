//! The CLI's scriptable surface: every command the plan promises exists in
//! help, the local ones answer without a daemon, and the failure contract
//! holds.

use std::process::Command;

fn cli() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_velo-cli"));
    command
        .env_remove("VELO_ACCOUNT")
        .env_remove("VELO_SOCKET")
        .env_remove("VELO_READONLY")
        .env_remove("VELO_LOCAL_ACCOUNT");
    command
}

/// `--help` names every top-level command the matrix promises.
#[test]
fn top_level_commands_exist() {
    let out = cli().arg("--help").output().expect("run the cli");
    assert!(out.status.success());
    let help = String::from_utf8_lossy(&out.stdout);
    for command in [
        "accounts", "auth", "calls", "channels", "chats", "contacts", "doctor", "groups",
        "history", "media", "messages", "poll", "presence", "profile", "send", "status", "store",
        "sync",
    ] {
        assert!(help.contains(command), "missing command: {command}");
    }
}

/// Each family names the subcommands added after the audit.
#[test]
fn new_subcommands_exist() {
    let cases: [(&str, &[&str]); 12] = [
        (
            "groups",
            &[
                "invite",
                "join",
                "permissions",
                "requests",
                "approve",
                "reject",
                "prune",
            ],
        ),
        ("contacts", &["show", "refresh", "alias", "tag", "untag"]),
        ("messages", &["export", "purge"]),
        ("poll", &["list", "show"]),
        ("media", &["backfill"]),
        ("chats", &["cleanup"]),
        ("profile", &["business"]),
        ("send", &["sticker", "select"]),
        ("presence", &["online", "offline"]),
        ("history", &["coverage", "backfill"]),
        ("channels", &["list", "show", "join", "leave"]),
        ("accounts", &["list", "use", "add", "remove"]),
    ];
    for (family, subs) in cases {
        let out = cli()
            .arg(family)
            .arg("--help")
            .output()
            .expect("run the cli");
        assert!(out.status.success(), "no help for {family}");
        let help = String::from_utf8_lossy(&out.stdout);
        for sub in subs {
            assert!(help.contains(sub), "{family} is missing {sub}");
        }
    }
}

/// `accounts use` answers locally: selecting is choosing a socket, not
/// talking to a daemon.
#[test]
fn accounts_use_needs_no_daemon() {
    let out = cli()
        .args(["accounts", "use", "work"])
        .env("VELO_SOCKET", "/tmp/velo-cli-test-nonexistent.sock")
        .output()
        .expect("run the cli");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "export VELO_ACCOUNT=work"
    );
}

/// An account id a shell would have to quote is refused, not echoed: the
/// export line goes through `eval`, so anything outside the charset is both a
/// collision risk and an injection.
#[test]
fn accounts_use_rejects_an_unsafe_id() {
    for id in ["wo/rk", "wo!rk", "wo rk", "work;rm -rf /", "work$HOME"] {
        let out = cli()
            .args(["accounts", "use", id])
            .output()
            .expect("run the cli");
        assert_ne!(out.status.code(), Some(0), "accepted {id:?}");
        assert!(
            String::from_utf8_lossy(&out.stdout).is_empty(),
            "printed an export for {id:?}"
        );
    }
}

/// `accounts use default` clears the selection, and nothing quotes it.
#[test]
fn accounts_use_default_unsets() {
    let out = cli()
        .args(["accounts", "use", "default"])
        .output()
        .expect("run the cli");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "unset VELO_ACCOUNT"
    );
}

/// An invalid `--account` is exit 2 with a machine-readable error, before any
/// socket is opened.
#[test]
fn an_invalid_account_flag_is_refused() {
    let out = cli()
        .args(["--account", "wo/rk", "status"])
        .output()
        .expect("run the cli");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stdout).is_empty());
}

/// `--account` overrides the environment when the connection is resolved,
/// which is what makes the flag usable in a shell that already exports a
/// default profile. The error names the endpoint for the flag's profile, not
/// the environment's.
///
/// Run from a private directory holding a copy of the binary and nothing
/// else, with a private runtime directory: no `velod` sits beside it to
/// start and no daemon can already be listening, so the CLI reports the
/// endpoint it looked for. A workspace `cargo test` leaves a real
/// `velod` in `target/debug/`, which is what a test run from there would
/// otherwise start and connect to.
#[test]
fn the_account_flag_beats_the_environment() {
    let dir = std::env::temp_dir().join(format!("velo-cli-flag-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let binary = dir.join(if cfg!(windows) {
        "velo-cli.exe"
    } else {
        "velo-cli"
    });
    std::fs::copy(env!("CARGO_BIN_EXE_velo-cli"), &binary).expect("a copy of the cli");

    // A profile name no real daemon uses, so a socket that somehow already
    // exists for it cannot be what this test reaches.
    let chosen = "flagprobe";
    let inherited = "envprobe";
    let out = Command::new(&binary)
        .args(["--json", "--account", chosen, "status"])
        .env("VELO_ACCOUNT", inherited)
        .env("XDG_RUNTIME_DIR", &dir)
        .env("TMPDIR", &dir)
        .output()
        .expect("run the cli");
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    let parsed: serde_json::Value =
        serde_json::from_str(&stderr).expect("structured json error on stderr");
    assert_eq!(parsed["ok"], serde_json::json!(false));
    assert_eq!(
        parsed["error"]["code"],
        serde_json::json!("daemon_not_running")
    );
    let message = parsed["error"]["message"].as_str().unwrap_or_default();
    // The profile is suffixed onto the endpoint name on every platform: a
    // Unix socket is `daemon-<id>.sock` and a Windows pipe ends `...-<id>`.
    assert!(
        message.contains(chosen),
        "the flag did not select its profile: {message}"
    );
    assert!(
        !message.contains(inherited),
        "the environment profile was selected over the flag: {message}"
    );
}

/// An invalid environment profile is refused before anything connects.
#[test]
fn an_invalid_environment_account_is_refused() {
    let out = cli()
        .arg("status")
        .env("VELO_ACCOUNT", "wo/rk")
        .output()
        .expect("run the cli");
    assert_eq!(out.status.code(), Some(2));
}

/// A dead socket is exit 2 with a machine-readable error, not a panic. An
/// explicit `--socket` never spawns a daemon.
#[test]
fn dead_socket_is_a_clean_error() {
    let out = cli()
        .args(["--socket", "/tmp/velo-cli-test-nonexistent.sock", "status"])
        .output()
        .expect("run the cli");
    assert_eq!(out.status.code(), Some(2));
}

/// `--json` errors carry the code and go to stderr, so a script reading
/// stdout never gets a human sentence.
#[test]
fn json_errors_are_structured() {
    let out = cli()
        .args([
            "--json",
            "--socket",
            "/tmp/velo-cli-test-nonexistent.sock",
            "status",
        ])
        .output()
        .expect("run the cli");
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    let parsed: serde_json::Value =
        serde_json::from_str(&stderr).expect("structured json error on stderr");
    assert_eq!(parsed["ok"], serde_json::json!(false));
    assert_eq!(
        parsed["error"]["code"],
        serde_json::json!("socket_connect_failed")
    );
}

/// An unknown flag is refused by the parser rather than ignored.
#[test]
fn an_unknown_flag_is_refused() {
    let out = cli()
        .args([
            "messages",
            "list",
            "--chat",
            "x@s.whatsapp.net",
            "--nonsense",
        ])
        .output()
        .expect("run the cli");
    assert!(!out.status.success());
}

/// `--json` on a command that writes raw text is refused, not ignored: a
/// script asking for JSON must not get a shell fragment on stdout.
#[test]
fn json_is_refused_for_raw_text_commands() {
    for args in [
        vec!["--json", "completion", "--shell", "bash"],
        vec!["--json", "mcp"],
        vec!["--json", "accounts", "use", "work"],
    ] {
        let out = cli().args(&args).output().expect("run the cli");
        assert_eq!(out.status.code(), Some(1), "accepted {args:?}");
        assert!(
            out.stdout.is_empty(),
            "{args:?} wrote raw text to stdout under --json"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        let parsed: serde_json::Value =
            serde_json::from_str(&stderr).expect("structured json error on stderr");
        assert_eq!(parsed["ok"], serde_json::json!(false));
        assert_eq!(
            parsed["error"]["code"],
            serde_json::json!("output_mode_unsupported")
        );
    }
}

/// The same commands still work without `--json`.
#[test]
fn raw_text_commands_still_run_by_default() {
    let out = cli()
        .args(["accounts", "use", "work"])
        .output()
        .expect("run the cli");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "export VELO_ACCOUNT=work"
    );
}

/// `--read-only` refuses the local account mutations too.
///
/// `accounts add/remove` run in this process, before any handshake, so the
/// daemon-side gate never sees them. A read-only pass that could still wipe a
/// profile would be the promise broken by the one command it matters most for.
#[test]
fn read_only_refuses_local_account_mutations() {
    for args in [
        vec!["--read-only", "accounts", "add", "probe"],
        vec!["--read-only", "accounts", "remove", "probe"],
    ] {
        let out = cli().args(&args).output().expect("run the cli");
        assert_eq!(out.status.code(), Some(1), "allowed {args:?}");
        assert!(
            out.stdout.is_empty(),
            "{args:?} wrote to stdout under --read-only"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("read_only_violation"),
            "expected a read-only refusal, got {stderr}"
        );
    }
}

/// `sync` without `--follow` reports status, which is what the docs promise.
/// It must not silently succeed against a dead socket.
#[test]
fn sync_without_follow_reports_a_dead_daemon() {
    let out = cli()
        .args(["--socket", "/tmp/velo-cli-test-nonexistent.sock", "sync"])
        .output()
        .expect("run the cli");
    assert_eq!(out.status.code(), Some(2));
}

/// `messages export` continues from the daemon's `next_cursor`, never from a
/// message id: the id and the cursor are different strings, and a follow-up
/// `--before <id>` does not parse back into the position the page was read
/// from, so a multi-page export skips or repeats rows.
///
/// A real daemon is not needed, only the shape of its answers: a socket that
/// speaks the wire protocol well enough to page twice and records what the
/// second request asked for.
#[cfg(unix)]
#[test]
fn export_continues_from_the_daemon_cursor() {
    use std::io::{BufRead as _, BufReader, Write as _};

    let dir = std::env::temp_dir().join(format!("velo-cli-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let socket = dir.join("endpoint.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).expect("bind");

    let cursor = "m1:1700000000000:3";
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let recorder = std::sync::Arc::clone(&seen);

    /// One message, with every field `MessageDto` requires.
    fn message(id: &str, ts: i64) -> String {
        format!(
            r#"{{"id":"{id}","chat_jid":"c@s.whatsapp.net","sender_jid":"c@s.whatsapp.net","from_me":false,"timestamp_ms":{ts},"text":null,"kind":"text","status":"sent","is_starred":false,"reply_to_id":null,"media":null,"reactions":[]}}"#
        )
    }

    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept");
        let mut reader = BufReader::new(stream.try_clone().expect("clone"));
        let mut writer = stream;
        let mut line = String::new();

        // The daemon confirms the account before receiving business requests.
        reader.read_line(&mut line).expect("hello");
        writer
            .write_all(b"{\"id\":1,\"status\":\"ok\",\"type\":\"account_selected\",\"data\":{\"local_account\":2}}\n")
            .expect("answer hello");

        let mut page = 0;
        loop {
            line.clear();
            if reader.read_line(&mut line).expect("request") == 0 {
                break;
            }
            let request: serde_json::Value =
                serde_json::from_str(&line).expect("a wire request envelope");
            // Echo the id: a response is matched by the id it answers, and a
            // fixed one would leave the second request waiting forever.
            let id = request["id"].as_u64().unwrap_or(0);
            let before = request["params"]["before"].as_str().map(str::to_string);
            recorder
                .lock()
                .unwrap()
                .push(before.clone().unwrap_or_default());

            let (messages, next) = if page == 0 {
                page = 1;
                (
                    format!(
                        "[{}, {}, {}]",
                        message("m-10", 1000),
                        message("m-9", 900),
                        message("m-8", 800)
                    ),
                    format!(r#""{cursor}""#),
                )
            } else {
                (format!("[{}]", message("m-7", 700)), "null".to_string())
            };

            let answer = format!(
                "{{\"id\":{id},\"status\":\"ok\",\"type\":\"messages\",\"data\":{{\"messages\":{messages},\"next_cursor\":{next}}}}}\n"
            );
            writer.write_all(answer.as_bytes()).expect("answer page");
        }
    });

    let out = cli()
        .args([
            "--json",
            "--socket",
            socket.to_str().unwrap(),
            "messages",
            "export",
            "c@s.whatsapp.net",
            "--limit",
            "4",
        ])
        .output()
        .expect("run the cli");

    let _ = std::fs::remove_dir_all(&dir);
    server.join().expect("server thread");

    assert!(out.status.success(), "export failed: {:?}", out.status);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout).expect("json envelope");
    assert_eq!(
        parsed["data"].as_array().map(Vec::len),
        Some(4),
        "both pages were exported: {stdout}"
    );

    let requests = seen.lock().unwrap();
    assert_eq!(requests.len(), 2, "expected two pages: {requests:?}");
    assert!(
        requests[0].is_empty(),
        "the first page starts at the newest"
    );
    assert_eq!(
        requests[1], cursor,
        "the second page must continue from the daemon cursor, not a message id"
    );
}
/// A daemon predating account selection ignores unknown hello fields. Its Ack
/// must never authorize a send against the historical account by accident.
#[cfg(unix)]
#[test]
fn an_old_daemon_cannot_silently_ignore_local_account_selection() {
    use std::io::{BufRead as _, Write as _};
    let dir = std::env::temp_dir().join(format!("oxi-old-hello-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let socket = dir.join("daemon.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let mut reader = std::io::BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let hello: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(hello["params"]["local_account"], 2);
        assert_eq!(hello["params"]["account_selection"], true);
        reader
            .get_mut()
            .write_all(b"{\"id\":1,\"status\":\"ok\",\"type\":\"ack\"}\n")
            .unwrap();
        line.clear();
        assert_eq!(
            reader.read_line(&mut line).unwrap(),
            0,
            "no business request may follow an unconfirmed selection"
        );
    });
    let output = cli()
        .args([
            "--socket",
            socket.to_str().unwrap(),
            "--local-account",
            "2",
            "--json",
            "status",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["error"]["code"], "account_selection_unsupported");
    server.join().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

fn call_mcp_status(command: &mut Command) -> serde_json::Value {
    use std::io::Write as _;

    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = command.spawn().expect("spawn mcp --serve");
    {
        let mut stdin = child.stdin.take().expect("piped stdin");
        stdin
            .write_all(
                br#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"status","arguments":{}}}
"#,
            )
            .expect("write mcp request");
    }
    let out = child.wait_with_output().expect("wait for mcp --serve");
    assert!(
        out.status.success(),
        "mcp --serve failed ({:?}): {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(stdout.trim()).expect("valid json-rpc response")
}

/// Invalid `--account` / `VELO_ACCOUNT` / `--local-account` / `VELO_LOCAL_ACCOUNT`
/// must be rejected before `mcp --serve` enters its stdio loop.
#[test]
fn mcp_serve_validates_account_and_local_account() {
    use std::io::Write as _;

    for (args, env_pair) in [
        (vec!["--account", "wo/rk", "mcp", "--serve"], None),
        (vec!["mcp", "--serve"], Some(("VELO_ACCOUNT", "wo/rk"))),
        (vec!["--local-account", "0", "mcp", "--serve"], None),
        (vec!["mcp", "--serve"], Some(("VELO_LOCAL_ACCOUNT", "abc"))),
    ] {
        let mut command = cli();
        command
            .args(&args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        if let Some((key, val)) = env_pair {
            command.env(key, val);
        }
        let mut child = command.spawn().expect("spawn mcp --serve");
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
        }
        let out = child.wait_with_output().expect("wait for mcp --serve");
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit 2 for {args:?} / {env_pair:?}, got {:?}",
            out.status
        );
        assert!(
            out.stdout.is_empty(),
            "invalid startup wrote to stdout for {args:?}"
        );
    }
}

/// `mcp --serve` forwards `--socket` to the child CLI calls instead of
/// falling back to the default daemon endpoint.
#[test]
fn mcp_serve_forwards_socket_flag() {
    let mut command = cli();
    command.args([
        "--socket",
        "/tmp/velo-cli-mcp-nonexistent.sock",
        "mcp",
        "--serve",
    ]);
    let reply = call_mcp_status(&mut command);
    assert_eq!(reply["result"]["isError"], serde_json::json!(true));
    let text = reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default();
    let err: serde_json::Value =
        serde_json::from_str(text).expect("child json error inside mcp result");
    assert_eq!(
        err["error"]["code"],
        serde_json::json!("socket_connect_failed"),
        "expected socket_connect_failed, got {text}"
    );
}

/// `mcp --serve` forwards `--account` to child CLI calls so it overrides an
/// inherited `VELO_ACCOUNT`.
#[test]
fn mcp_serve_forwards_account_flag_over_environment() {
    let dir = std::env::temp_dir().join(format!("velo-cli-mcp-account-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let binary = dir.join(if cfg!(windows) {
        "velo-cli.exe"
    } else {
        "velo-cli"
    });
    std::fs::copy(env!("CARGO_BIN_EXE_velo-cli"), &binary).expect("a copy of the cli");

    let chosen = "mcpflagprobe";
    let inherited = "mcpenvprobe";
    let mut command = Command::new(&binary);
    command
        .env_remove("VELO_SOCKET")
        .env_remove("VELO_READONLY")
        .env_remove("VELO_LOCAL_ACCOUNT")
        .env("VELO_ACCOUNT", inherited)
        .env("XDG_RUNTIME_DIR", &dir)
        .env("TMPDIR", &dir)
        .args(["--account", chosen, "mcp", "--serve"]);
    let reply = call_mcp_status(&mut command);
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(reply["result"]["isError"], serde_json::json!(true));
    let text = reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default();
    let err: serde_json::Value =
        serde_json::from_str(text).expect("child json error inside mcp result");
    assert_eq!(
        err["error"]["code"],
        serde_json::json!("daemon_not_running")
    );
    let message = err["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(chosen),
        "the flag did not select its profile: {message}"
    );
    assert!(
        !message.contains(inherited),
        "the environment profile was selected over the flag: {message}"
    );
}

#[cfg(unix)]
#[allow(clippy::disallowed_methods)]
fn accept_with_timeout(
    listener: &std::os::unix::net::UnixListener,
    timeout: std::time::Duration,
) -> Result<std::os::unix::net::UnixStream, String> {
    listener
        .set_nonblocking(true)
        .map_err(|err| format!("set listener nonblocking: {err}"))?;
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream
                    .set_nonblocking(false)
                    .map_err(|err| format!("set stream blocking: {err}"))?;
                stream
                    .set_read_timeout(Some(timeout))
                    .map_err(|err| format!("set stream read timeout: {err}"))?;
                return Ok(stream);
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= deadline {
                    return Err(format!(
                        "timed out after {timeout:?} waiting for child CLI to connect"
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(err) => return Err(format!("accept failed: {err}")),
        }
    }
}

/// `mcp --serve` forwards `--read-only` and `--local-account` into the child
/// CLI's daemon handshake.
#[cfg(unix)]
#[test]
fn mcp_serve_forwards_read_only_and_local_account_to_daemon() {
    use std::io::{BufRead as _, BufReader, Write as _};

    let dir = std::env::temp_dir().join(format!("velo-cli-mcp-daemon-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let socket = dir.join("endpoint.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).expect("bind");

    let seen_hello = std::sync::Arc::new(std::sync::Mutex::new(None::<serde_json::Value>));
    let recorder = std::sync::Arc::clone(&seen_hello);

    let server = std::thread::spawn(move || {
        let stream =
            accept_with_timeout(&listener, std::time::Duration::from_secs(5)).expect("accept");
        let mut reader = BufReader::new(stream.try_clone().expect("clone"));
        let mut writer = stream;
        let mut line = String::new();

        reader.read_line(&mut line).expect("hello");
        let hello: serde_json::Value = serde_json::from_str(&line).expect("hello json");
        *recorder.lock().unwrap() = Some(hello);
        writer
            .write_all(b"{\"id\":1,\"status\":\"ok\",\"type\":\"account_selected\",\"data\":{\"local_account\":2}}\n")
            .expect("answer hello");

        line.clear();
        if reader.read_line(&mut line).expect("request") > 0 {
            let request: serde_json::Value = serde_json::from_str(&line).expect("request json");
            let id = request["id"].as_u64().unwrap_or(0);
            let answer = format!(
                "{{\"id\":{id},\"status\":\"ok\",\"type\":\"status\",\"data\":{{\"state\":\"connected\",\"name\":null,\"phone\":null,\"jid\":null}}}}\n"
            );
            writer.write_all(answer.as_bytes()).expect("answer status");
        }
    });

    let mut command = cli();
    command.args([
        "--read-only",
        "--local-account",
        "2",
        "--socket",
        socket.to_str().unwrap(),
        "mcp",
        "--serve",
    ]);
    let reply = call_mcp_status(&mut command);

    let server_res = server.join();
    let _ = std::fs::remove_dir_all(&dir);
    server_res.expect("server thread");

    assert_eq!(reply["result"]["isError"], serde_json::json!(false));
    let hello = seen_hello
        .lock()
        .unwrap()
        .clone()
        .expect("daemon saw hello");
    assert_eq!(hello["params"]["read_only"], serde_json::json!(true));
    assert_eq!(hello["params"]["local_account"], serde_json::json!(2));
}

/// Positional MCP arguments that begin with `-` (such as `-50% off` or
/// `--help`) must be separated with `--` so the child `velo-cli` does not
/// parse them as CLI flags.
#[test]
fn mcp_send_message_with_leading_dash_text_is_not_parsed_as_flag() {
    use std::io::Write as _;

    let mut command = cli();
    command
        .args(["--read-only", "mcp", "--serve"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = command.spawn().expect("spawn mcp --serve");
    {
        let mut stdin = child.stdin.take().expect("piped stdin");
        stdin
            .write_all(
                br#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"send_message","arguments":{"to":"5511999990001","text":"--help"}}}
"#,
            )
            .expect("write mcp request");
    }
    let out = child.wait_with_output().expect("wait for mcp --serve");
    assert!(
        out.status.success(),
        "mcp --serve failed ({:?}): {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let reply: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim())
            .expect("valid json-rpc response");
    assert_eq!(
        reply["result"]["isError"],
        serde_json::json!(true),
        "expected read-only error, got {reply}"
    );
    let body = reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default();
    assert!(
        !body.contains("Usage:"),
        "leading-dash text was parsed as --help: {body}"
    );
}
