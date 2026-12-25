use crate::gpu::{ActiveLayer, Layers, Lighting};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Default)]
pub struct Appearance {
    lighting: Lighting,
    layers: Layers,
    canvas_tilt: egui::Vec2,
    neural_gloss: bool,
}

impl Appearance {
    pub fn new(
        lighting: Lighting,
        mut layers: Layers,
        canvas_tilt: egui::Vec2,
        neural_gloss: bool,
    ) -> Self {
        // Switching the active tool layer alone does not change the picture.
        layers.active = ActiveLayer::Paint;
        Self {
            lighting,
            layers,
            canvas_tilt,
            neural_gloss,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct SaveStamp {
    revision: u64,
    appearance: Appearance,
}

#[derive(Default)]
pub struct DocumentState {
    revision: u64,
    saved: SaveStamp,
}

impl DocumentState {
    pub fn changed(&mut self) {
        self.revision += 1;
    }

    pub fn stamp(&self, appearance: Appearance) -> SaveStamp {
        SaveStamp {
            revision: self.revision,
            appearance,
        }
    }

    pub fn mark_saved(&mut self, stamp: SaveStamp) {
        self.saved = stamp;
    }

    pub fn is_dirty(&self, appearance: Appearance) -> bool {
        self.revision != self.saved.revision || appearance != self.saved.appearance
    }
}

pub fn name(path: Option<&Path>) -> String {
    path.and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Untitled".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_an_older_snapshot_does_not_mark_new_edits_clean() {
        let mut document = DocumentState::default();
        let appearance = Appearance::default();
        assert!(!document.is_dirty(appearance));
        document.changed();
        let in_flight = document.stamp(appearance);
        document.changed();
        document.mark_saved(in_flight);
        assert!(document.is_dirty(appearance));
        document.mark_saved(document.stamp(appearance));
        assert!(!document.is_dirty(appearance));
        let changed_light = Appearance::new(
            Lighting {
                specular_sheen: 0.35,
                ..Lighting::default()
            },
            Layers::default(),
            egui::Vec2::ZERO,
            false,
        );
        assert!(document.is_dirty(changed_light));
        document.mark_saved(document.stamp(changed_light));
        assert!(!document.is_dirty(changed_light));
        assert!(document.is_dirty(Appearance {
            neural_gloss: true,
            ..changed_light
        }));
        assert!(document.is_dirty(Appearance {
            canvas_tilt: egui::vec2(5.0, 0.0),
            ..changed_light
        }));
    }
}
