//! Keep startup and recent shutdown evidence even after a long mouse drag.
use serde_json::{Value, json};

const LIMIT: usize = 256;

pub(crate) fn push(rows: &mut Vec<Value>, ms: i64, event: &str, value: Value) -> bool {
    let previous = rows.last().and_then(|row| row["seq"].as_u64());
    let seq = previous.unwrap_or(0) + 1;
    let compact = rows.len() >= LIMIT;
    if compact {
        // Keep the first and last readings in a drag, including transitions
        // between windowed and maximized. Keep the latest 32 events verbatim.
        let mut keep = [true; LIMIT];
        for i in 12..LIMIT - 32 {
            let row = &rows[i];
            if row["event"] == "bounds_changed" {
                let same = |other: &Value| {
                    other["event"] == row["event"]
                        && other["value"]["maximized"] == row["value"]["maximized"]
                };
                keep[i] = !(same(&rows[i - 1]) && same(&rows[i + 1]));
            }
        }
        let mut flags = keep.into_iter();
        rows.retain(|_| flags.next().unwrap_or(true));
        // Bound long sessions with many independent actions too.
        if rows.len() > LIMIT - 32 {
            rows.drain(12..76);
        }
    }
    let omitted = seq - rows.len() as u64 - 1;
    rows.push(json!({
        "seq":seq,"ms":ms,"event":event,"value":value,"omitted_before":omitted
    }));
    compact
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_drag_preserves_startup_and_shutdown() {
        let mut rows = Vec::new();
        push(&mut rows, 0, "loaded", Value::Null);
        for ms in 1..=1000 {
            let value = json!({"x":ms,"maximized":false});
            push(&mut rows, ms, "bounds_changed", value);
        }
        push(&mut rows, 1001, "tray_quit", Value::Null);
        push(&mut rows, 1002, "written", Value::Null);
        assert_eq!(rows[0]["event"], "loaded");
        assert_eq!(rows[rows.len() - 3]["value"]["x"], 1000);
        assert_eq!(rows[rows.len() - 2]["event"], "tray_quit");
        assert_eq!(rows.last().unwrap()["seq"], 1003);
        assert!(rows.len() <= LIMIT);
    }

    #[test]
    fn repeated_measurements_cannot_crowd_out_exit() {
        let mut rows = Vec::new();
        for ms in 0..500 {
            push(&mut rows, ms, "measured", Value::Null);
        }
        push(&mut rows, 501, "quit_snapshot", Value::Null);
        assert_eq!(rows[0]["seq"], 1);
        assert_eq!(rows.last().unwrap()["event"], "quit_snapshot");
        assert!(rows.len() <= LIMIT);
    }
}
