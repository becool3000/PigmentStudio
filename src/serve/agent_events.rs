//! Reads painting events sent by agents. Recordings loaded from disk do not pass through here,
//! so their replay is unaffected by these defaults.

use super::{BrushKind, RecordedEvent};
use serde::{de::Error, Deserialize, Deserializer};
use serde_json::Value;

const SAMPLE_FIELDS: [&str; 5] = ["x", "y", "pressure", "timestamp_ms", "angle_deg"];

pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<RecordedEvent>, D::Error> {
    let mut events = Vec::new();
    let mut generated = 0;
    for (index, event) in Vec::<Value>::deserialize(deserializer)?
        .into_iter()
        .enumerate()
    {
        let error = |err: String| D::Error::custom(format!("events[{index}]: {err}"));
        let items = super::gestures::expand(event).map_err(error)?;
        generated += items.len().saturating_sub(1);
        if generated > 1024 {
            return Err(D::Error::custom(
                "Split generated marks into smaller requests",
            ));
        }
        for item in items {
            events.push(parse(item).map_err(error)?);
        }
    }
    Ok(events)
}

fn parse(mut event: Value) -> Result<RecordedEvent, String> {
    check_samples(&event)?;
    use_current_brush(&mut event);
    serde_json::from_value(event).map_err(|err| err.to_string())
}

/// Recorded samples ignore unknown fields so older files keep loading. Agents get an error.
fn check_samples(event: &Value) -> Result<(), String> {
    let samples = event["samples"].as_array().into_iter().flatten();
    for (index, sample) in samples.enumerate() {
        let unknown = sample
            .as_object()
            .into_iter()
            .flat_map(|fields| fields.keys())
            .find(|field| !SAMPLE_FIELDS.contains(&field.as_str()));
        if let Some(field) = unknown {
            return Err(format!(
                "samples[{index}] has unknown field `{field}`, expected one of {}",
                SAMPLE_FIELDS.map(|name| format!("`{name}`")).join(", ")
            ));
        }
    }
    Ok(())
}

/// New oil strokes use the desktop's contact model unless the agent chose otherwise. The flag
/// becomes part of the event, so the saved recording replays the same way.
fn use_current_brush(event: &mut Value) {
    let is_set = |field: &str| event[field] == Value::Bool(true);
    if event["type"] != "stroke"
        || [
            "ink",
            "charcoal",
            "legacy_sweep",
            "legacy_reservoir",
            "directional_mop",
        ]
        .into_iter()
        .any(is_set)
    {
        return;
    }
    let Ok(brush) = BrushKind::deserialize(&event["brush"]) else {
        return;
    };
    if let Some(fields) = event.as_object_mut() {
        fields
            .entry(brush.contact_flag())
            .or_insert(Value::Bool(true));
    }
}

#[cfg(test)]
mod tests {
    use crate::serve::ServeRequest;
    use serde_json::{json, Value};

    fn stroke(fields: Value) -> Result<Value, String> {
        let mut event = json!({"type": "stroke", "surface": "canvas", "brush": "round",
            "samples": [{"x": 1, "y": 1, "pressure": 1}]});
        for (key, value) in fields.as_object().unwrap() {
            event[key] = value.clone();
        }
        let request = json!({"op": "apply", "events": [event]});
        match serde_json::from_value(request).map_err(|err| err.to_string())? {
            ServeRequest::Apply { events } => Ok(serde_json::to_value(&events[0]).unwrap()),
            other => panic!("expected apply, got {other:?}"),
        }
    }

    #[test]
    fn agent_strokes_default_to_the_current_brush_model() {
        for (brush, flag) in [
            ("round", "round_pressure"),
            ("flat", "bristle_sweep"),
            ("filbert", "filbert_sweep"),
            ("fan", "fan_sweep"),
            ("palette_knife", "knife_sweep"),
            ("soft_mop", "mop_sweep"),
        ] {
            assert_eq!(stroke(json!({"brush": brush})).unwrap()[flag], true);
            let mut explicit = json!({"brush": brush});
            explicit[flag] = false.into();
            assert_eq!(stroke(explicit).unwrap()[flag], false);
        }
        for original in ["ink", "charcoal", "legacy_sweep", "legacy_reservoir"] {
            let mut fields = json!({});
            fields[original] = true.into();
            assert_eq!(stroke(fields).unwrap()["round_pressure"], false);
        }
    }

    #[test]
    fn unknown_agent_fields_are_rejected() {
        for request in [
            json!({"op": "capture", "out": "x.png", "max_edges": 64}),
            json!({"op": "apply", "events": [], "dry_run": true}),
            json!({"op": "edit_stroke", "id": "s1", "recipe": [1]}),
        ] {
            let error = serde_json::from_value::<ServeRequest>(request).unwrap_err();
            assert!(error.to_string().contains("unknown field"), "{error}");
        }
        let edit = json!({"op": "edit_stroke", "id": "s1", "diameter": 9});
        assert!(serde_json::from_value::<ServeRequest>(edit).is_ok());
        assert!(stroke(json!({"size": 9})).unwrap_err().contains("`size`"));
        let error = stroke(json!({"samples": [{"x": 1, "y": 1, "pressure": 1, "tilt": 4}]}));
        assert!(error
            .unwrap_err()
            .contains("events[0]: samples[0] has unknown field `tilt`"));
    }
}
