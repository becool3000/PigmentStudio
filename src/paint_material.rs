//! Validated agent paint material, serialized as resolved lighting values.
use crate::cabinet::SheenCategory;
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct PaintMaterial {
    pub reflection_strength: f32,
    pub roughness: f32,
}

impl PaintMaterial {
    pub fn validate(self) -> Result<Self, String> {
        if !(0.0..=1.0).contains(&self.reflection_strength)
            || !(0.0..=1.0).contains(&self.roughness)
        {
            return Err(
                "Material reflection_strength and roughness must be finite values from 0 to 1."
                    .into(),
            );
        }
        Ok(self)
    }

    pub fn values(self) -> [f32; 2] {
        [self.reflection_strength, self.roughness]
    }
}

impl From<SheenCategory> for PaintMaterial {
    fn from(category: SheenCategory) -> Self {
        let values = category.render_values();
        Self {
            reflection_strength: values.reflection_strength,
            roughness: values.roughness,
        }
    }
}

impl<'de> Deserialize<'de> for PaintMaterial {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Values {
            reflection_strength: f32,
            roughness: f32,
        }
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Input {
            Preset(SheenCategory),
            Values(Values),
        }
        let material = match Input::deserialize(deserializer)? {
            Input::Preset(category) => category.into(),
            Input::Values(values) => Self {
                reflection_strength: values.reflection_strength,
                roughness: values.roughness,
            },
        };
        material.validate().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::RecordedEvent;
    use serde_json::json;

    #[test]
    fn material_presets_freeze_to_numeric_values_and_reject_bad_input() {
        let event: RecordedEvent = serde_json::from_value(json!({
            "type":"set_mix","brush":"round","recipe":[0,0,0,0,0,0,0,1],"sheen":"high_gloss"
        }))
        .unwrap();
        let frozen = serde_json::to_value(&event).unwrap();
        assert_eq!(frozen["material"]["reflection_strength"], 1.0);
        assert!((frozen["material"]["roughness"].as_f64().unwrap() - 0.16).abs() < 1e-6);
        assert!(frozen.get("sheen").is_none());
        let decoded: RecordedEvent = serde_json::from_value(frozen.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), frozen);
        for invalid in [
            json!("polished"),
            json!({"reflection_strength":1.1,"roughness":0.2}),
            json!({"reflection_strength":0.5,"roughness":-0.1}),
            json!({"reflection_strength":0.5,"roughnes":0.2}),
        ] {
            assert!(serde_json::from_value::<PaintMaterial>(invalid).is_err());
        }
        assert!(serde_json::from_value::<RecordedEvent>(json!({"type":"set_mix","brush":"round","recipe":[0,0,0,0,0,0,0,1],"sheen_level":"matte"})).is_err());
    }
}
