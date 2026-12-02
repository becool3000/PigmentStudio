use std::{cell::RefCell, path::PathBuf};

use super::PenSample;

#[derive(Default)]
pub struct PenInput {
    samples: RefCell<Vec<PenSample>>,
}

impl PenInput {
    pub fn attach(_window: &winit::window::Window) -> Result<Self, String> {
        Ok(Self::default())
    }

    pub fn surfaces(&self, _surfaces: [Option<egui::Rect>; 3], _overlay: Option<egui::Rect>) {}

    pub fn drain(&self) -> Vec<PenSample> {
        self.samples.take()
    }

    pub fn defer(&self, samples: &[PenSample]) {
        self.samples
            .borrow_mut()
            .splice(0..0, samples.iter().copied());
    }

    pub fn trace(&self, _message: std::fmt::Arguments<'_>) {}

    pub fn save_trace(&self) -> Result<PathBuf, String> {
        Err("Input tracing records Windows pen messages only.".into())
    }

    pub fn reset_contact(&self) {
        self.samples.borrow_mut().clear();
    }
}
