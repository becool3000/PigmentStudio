//! User-editable estimated sheen categories for the built-in pigment catalog.

use crate::cabinet::{PigmentDef, SheenCategory, SheenRenderValues};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PigmentSheenSettings {
    overrides: HashMap<String, SheenCategory>,
}

impl PigmentSheenSettings {
    pub fn load() -> Self {
        settings_path()
            .map(|path| Self::load_from(&path))
            .unwrap_or_default()
    }

    fn load_from(path: &std::path::Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn level(&self, pigment: &PigmentDef) -> SheenCategory {
        self.overrides
            .get(pigment.id)
            .copied()
            .unwrap_or(pigment.sheen)
    }

    pub fn is_overridden(&self, pigment: &PigmentDef) -> bool {
        self.overrides.contains_key(pigment.id)
    }

    pub fn set(&mut self, pigment: &PigmentDef, level: SheenCategory) {
        if level == pigment.sheen {
            self.overrides.remove(pigment.id);
        } else {
            self.overrides.insert(pigment.id.to_owned(), level);
        }
    }

    pub fn reset(&mut self, pigment: &PigmentDef) {
        self.overrides.remove(pigment.id);
    }

    /// Approximate a sheen profile for each of the eight conserved paint channels.
    /// The renderer weights these profiles by the channel masses at each pixel.
    pub fn channel_profiles(&self) -> [SheenRenderValues; 8] {
        let mut strength_sum = [0.0; 8];
        let mut roughness_sum = [0.0; 8];
        let mut recipe_sum = [0.0; 8];
        for pigment in crate::cabinet::PIGMENTS {
            let values = self.level(pigment).render_values();
            for channel in 0..8 {
                let weight = pigment.recipe[channel].max(0.0);
                strength_sum[channel] += values.reflection_strength * weight;
                roughness_sum[channel] += values.roughness * weight;
                recipe_sum[channel] += weight;
            }
        }
        std::array::from_fn(|channel| {
            let weight = recipe_sum[channel].max(f32::EPSILON);
            SheenRenderValues {
                reflection_strength: strength_sum[channel] / weight,
                roughness: roughness_sum[channel] / weight,
            }
        })
    }

    pub fn channel_values(&self) -> [[f32; 2]; 8] {
        self.channel_profiles()
            .map(|profile| [profile.reflection_strength, profile.roughness])
    }

    pub fn save(&self) -> Result<(), String> {
        let path = settings_path().ok_or("Local app data is unavailable")?;
        self.save_to(&path)
    }

    fn save_to(&self, path: &std::path::Path) -> Result<(), String> {
        let parent = path.parent().ok_or("Settings path has no parent")?;
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let mut file =
            tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
        serde_json::to_writer_pretty(&mut file, self).map_err(|error| error.to_string())?;
        file.persist(path).map_err(|error| error.to_string())?;
        Ok(())
    }
}

fn settings_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|root| {
        PathBuf::from(root)
            .join("Pigment Studio")
            .join("pigment-sheen.json")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheen_defaults_are_estimated_and_user_override_can_reset() {
        assert!(crate::cabinet::PIGMENTS
            .iter()
            .all(|pigment| pigment.sheen_is_estimate));
        let pigment = crate::cabinet::find_pigment("phthalo_blue").unwrap();
        assert!(pigment.sheen_is_estimate);
        let mut settings = PigmentSheenSettings::default();
        assert_eq!(settings.level(pigment), pigment.sheen);
        let default_profiles = settings.channel_profiles();
        settings.set(pigment, SheenCategory::Matte);
        assert_eq!(settings.level(pigment), SheenCategory::Matte);
        assert!(settings.is_overridden(pigment));
        let edited_profiles = settings.channel_profiles();
        for channel in 0..8 {
            if pigment.recipe[channel] > 0.0 {
                assert_ne!(default_profiles[channel], edited_profiles[channel]);
            }
        }
        settings.reset(pigment);
        assert_eq!(settings.level(pigment), pigment.sheen);
        assert!(!settings.is_overridden(pigment));

        settings.set(pigment, SheenCategory::Matte);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("pigment-sheen.json");
        settings.save_to(&path).unwrap();
        let loaded = PigmentSheenSettings::load_from(&path);
        assert_eq!(loaded.level(pigment), SheenCategory::Matte);
        assert!(loaded.is_overridden(pigment));
    }

    #[test]
    fn sheen_categories_map_monotonically_to_lighting_values() {
        let values = crate::cabinet::SheenCategory::ALL.map(|category| category.render_values());
        for pair in values.windows(2) {
            assert!(pair[0].reflection_strength < pair[1].reflection_strength);
            assert!(pair[0].roughness > pair[1].roughness);
        }
        assert!(values
            .iter()
            .all(|value| (0.0..=1.0).contains(&value.reflection_strength)));
        assert!(values
            .iter()
            .all(|value| (0.0..=1.0).contains(&value.roughness)));
    }
}
