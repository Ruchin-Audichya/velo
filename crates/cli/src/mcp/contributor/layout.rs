//! One explicit, fixed-purpose sibling executable. No client-controlled paths,
//! environment settings, command lines or shell interpolation.
use std::io::Read as _;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::Result;

pub(super) fn inspect() -> Result {
    let start = Instant::now();
    let exe = std::env::current_exe()
        .map_err(|_| "cli_path_unavailable")?
        .with_file_name(format!("velo{}", std::env::consts::EXE_SUFFIX));
    let mut command = Command::new(exe);
    super::super::hide_console(&mut command);
    let mut child = command
        .arg("--qa-layout")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "layout_helper_unavailable")?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err("layout_helper_failed"),
            Ok(None) if start.elapsed() < Duration::from_secs(8) => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("layout_helper_timeout");
            }
        }
    }
    let output = child.stdout.take().ok_or("missing_probe_output")?;
    let report: Value = serde_json::from_reader(output.take(4096)).map_err(|_| "invalid_report")?;
    if report["version"] != env!("CARGO_PKG_VERSION") {
        return Err("version_mismatch");
    }
    let rows = report["rows"].as_array().ok_or("invalid_report")?;
    if rows.len() != 36 || !rows.iter().all(valid_row) {
        return Err("invalid_report");
    }
    let failed = rows.iter().filter(|row| row[6] == false).count();
    Ok(json!({
        "source":"ResponsiveLayout","rendered":false,"height":900,"density":"comfortable",
        "columns":["width","font","group","available_px","required_px","media_px","fits"],
        "rows":rows,"failed":failed,"elapsed_ms_including_startup":start.elapsed().as_millis()
    }))
}

fn valid_row(row: &Value) -> bool {
    row.as_array().is_some_and(|fields| {
        fields.len() == 7
            && fields[2].is_boolean()
            && fields[6].is_boolean()
            && [0, 1, 3, 4, 5].iter().all(|&i| fields[i].is_number())
    })
}
