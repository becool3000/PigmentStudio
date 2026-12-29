//! Add machine-readable context without changing the original error string.
use serde_json::{json, Value};

pub(super) fn details(line: &str, message: &str) -> Value {
    let Ok(root) = serde_json::from_str::<Value>(line) else {
        return json!({"code":"invalid_json","suggestion":"Send one complete JSON object on a single line."});
    };
    let request = if root["op"] == "run_job" {
        &root["request"]
    } else {
        &root
    };
    let op = request["op"].as_str().filter(|s| s.len() < 128);
    if message.starts_with("Revision mismatch") {
        return json!({"code":"revision_conflict","op":op,"field":"expected_revision",
            "received":request["expected_revision"].as_u64(),
            "suggestion":"Read session_info and reconcile the latest revision."});
    }
    let diagnostic = |field: String, received: &Value, allowed: &str| {
        let mut detail = json!({"code":"invalid_field","op":op,"field":field,"allowed":allowed,
            "suggestion":format!("Check {field}. Expected {allowed}.")});
        if received.is_number()
            || received.is_boolean()
            || received.as_str().is_some_and(|s| s.len() < 128)
        {
            detail["received"] = received.clone();
        }
        detail
    };
    if message.starts_with("Cancelled ") {
        return json!({"code":"cancelled","op":op,"suggestion":"Read progress.json. Inspect the current painting or completed PNG prefix before resuming."});
    }
    if message.contains("offset[") || message.contains("offset must be") {
        for i in 0..2 {
            if message.contains(&format!("offset[{i}]")) {
                return diagnostic(
                    format!("offset[{i}]"),
                    &request["offset"][i],
                    "signed whole pixels",
                );
            }
        }
        return diagnostic("offset".into(), &Value::Null, "[x, y] in whole pixels");
    }
    if message.starts_with("Invalid request JSON") {
        for key in [
            "keep",
            "interval_seconds",
            "fps",
            "max_edge",
            "hold",
            "count",
            "frame",
            "expected_revision",
            "additional_drawings",
        ] {
            if let Some(v) = request.get(key) {
                if !v.is_null() && v.as_u64().is_none() {
                    return diagnostic(key.into(), v, "a nonnegative integer");
                }
            }
        }
        for key in ["path", "directory", "out"] {
            if let Some(v) = request.get(key) {
                if !v.is_null() && !v.is_string() {
                    return diagnostic(key.into(), v, "a path string");
                }
            }
        }
    }
    if let Some(events) = request["events"].as_array() {
        let idx = message
            .split_once("events[")
            .and_then(|(_, v)| v.split_once(']'))
            .and_then(|(n, _)| n.parse::<usize>().ok());
        for (i, event) in events.iter().enumerate() {
            if idx.is_some_and(|n| n != i) {
                continue;
            }
            let field = |key: &str, v: &Value, allowed: &str| {
                diagnostic(format!("events[{i}].{key}"), v, allowed)
            };
            if let Some(d) = event.get("diameter") {
                if !d.is_null() && !d.as_f64().is_some_and(|n| (1.0..=512.0).contains(&n)) {
                    return field("diameter", d, "1 to 512 pixels");
                }
            }
            if let Some(samples) = event["samples"].as_array() {
                for (j, s) in samples.iter().enumerate() {
                    for key in ["x", "y", "pressure", "timestamp_ms"] {
                        if let Some(v) = s.get(key) {
                            if key == "pressure"
                                && !v.as_f64().is_some_and(|n| (0.0..=1.0).contains(&n))
                            {
                                return field(&format!("samples[{j}].pressure"), v, "0 to 1");
                            }
                            if !v.is_number() {
                                return field(&format!("samples[{j}].{key}"), v, "a number");
                            }
                        }
                    }
                }
            }
            if idx == Some(i) {
                let prefix = format!("events[{i}]");
                let mut path = prefix.clone();
                if let Some((_, tail)) = message.split_once("samples[") {
                    if let Some((n, _)) = tail.split_once(']') {
                        if let Ok(n) = n.parse::<usize>() {
                            path.push_str(&format!(".samples[{n}]"));
                        }
                    }
                }
                if let Some(key) = named_field(message) {
                    path.push_str(&format!(".{key}"));
                }
                return diagnostic(path, &Value::Null, "a valid event from the painting guide");
            }
        }
    }
    if let Some(key) = named_field(message) {
        return diagnostic(
            key.into(),
            &request[key],
            "a supported field for this operation",
        );
    }
    for (key, allowed) in [
        ("interval_seconds", "1 to 86400"),
        ("keep", "1 to 32"),
        ("fps", "1 to 60"),
        ("hold", "1 to 600"),
        ("max_edge", "a positive integer"),
    ] {
        if message.starts_with(key) {
            return diagnostic(key.into(), &request[key], allowed);
        }
    }
    let (code, hint) = if message.starts_with("Invalid request JSON") {
        (
            "invalid_request",
            "Check capabilities and verify the operation and field types.",
        )
    } else {
        (
            "operation_failed",
            "Read error and check the current session_info before retrying.",
        )
    };
    json!({"code":code,"op":op,"suggestion":hint})
}

fn named_field(message: &str) -> Option<&str> {
    ["unknown field `", "missing field `"]
        .iter()
        .find_map(|start| message.split_once(start)?.1.split_once('`').map(|x| x.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identifies_nested_fields_and_preserves_zero() {
        let d = details(
            r#"{"op":"run_job","request":{"op":"bulk_apply","events":[{},{"diameter":0}]}}"#,
            "Invalid request JSON: events[1]: invalid controls",
        );
        assert_eq!(d["op"], "bulk_apply");
        assert_eq!(d["field"], "events[1].diameter");
        assert_eq!(d["received"], 0);
        let d = details(
            r#"{"op":"apply","events":[{"samples":[{"pressure":2}]}]}"#,
            "events[0]: invalid sample",
        );
        assert_eq!(d["field"], "events[0].samples[0].pressure");
    }
    #[test]
    fn classify_request_errors() {
        assert_eq!(details("{", "invalid")["code"], "invalid_json");
        assert_eq!(
            details(
                r#"{"op":"change_film","fps":"fast"}"#,
                "Invalid request JSON: wrong type"
            )["field"],
            "fps"
        );
        assert_eq!(
            details(r#"{"op":"apply_batch"}"#, "Revision mismatch: expected 0")["code"],
            "revision_conflict"
        );
    }
}
