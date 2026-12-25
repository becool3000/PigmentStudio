//! Glass plates for agents that paint without the window.

use super::{BatchUndo, Checkpoint, ServeSession, StrokeUndo};
use crate::film_export::{Filming, Plan, Request};
use crate::{
    gpu::{Command, PaintGpu},
    plates::{Easel, PerPlate, PlateRequest, Plates},
};
use serde_json::Value;
use std::collections::VecDeque;

/// What a session keeps for each drawing besides its paint.
#[derive(Default)]
pub struct Progress {
    tile_state: bool,
    applied_len: usize,
    checkpoints: Vec<Checkpoint>,
    batch_undo: VecDeque<BatchUndo>,
    stroke_undo: VecDeque<StrokeUndo>,
}

impl PerPlate for Progress {
    fn for_new_plate(&self) -> Self {
        Self {
            tile_state: self.tile_state,
            ..Default::default()
        }
    }

    fn for_copy(&self) -> Self {
        Self {
            tile_state: self.tile_state,
            applied_len: self.applied_len,
            ..Default::default()
        }
    }

    fn forget_undo(&mut self) {
        self.checkpoints.clear();
        self.batch_undo.clear();
    }

    // A session doesn't follow which jars are full.
    fn jars(&self) -> Vec<bool> {
        Vec::new()
    }

    fn open(_: &[bool], _: &[u8]) -> Self {
        Self::default()
    }
}

impl ServeSession {
    pub(super) fn run_plates(
        &mut self,
        request: PlateRequest,
        expected_revision: Option<u64>,
    ) -> Result<Value, String> {
        if let Some(expected) = expected_revision {
            self.check_revision(expected)?;
        }
        if self.applied_len != self.recording.events.len() {
            return Err("The recording is incomplete. Load a valid one first.".into());
        }
        let changes = !matches!(request, PlateRequest::List);
        let mut progress = Progress {
            tile_state: self.tile_state,
            applied_len: self.applied_len,
            checkpoints: std::mem::take(&mut self.checkpoints),
            batch_undo: std::mem::take(&mut self.batch_undo),
            stroke_undo: std::mem::take(&mut self.stroke_undo),
        };
        let result = self.plates.run(
            request,
            Easel {
                device: &self.device,
                queue: &self.queue,
                paint: &mut self.paint,
                recording: &mut self.recording,
                extra: &mut progress,
            },
        );
        self.tile_state = progress.tile_state;
        self.paint.tile = progress.tile_state;
        self.applied_len = progress.applied_len;
        self.checkpoints = progress.checkpoints;
        self.batch_undo = progress.batch_undo;
        self.stroke_undo = progress.stroke_undo;
        let mut reply = result?;
        self.revision += u64::from(changes);
        reply["revision"] = self.revision.into();
        Ok(reply)
    }

    /// Returns to an ordinary painting before another one is loaded.
    pub(super) fn drop_plates(&mut self) {
        self.plates = Plates::default();
        self.submit(&[Command::SetCoats(None)]);
    }

    /// The canvas to look at, with all plates.
    pub(super) fn shown(&mut self) -> &mut PaintGpu {
        self.plates
            .show_now(&self.device, &self.queue, &mut self.paint)
    }

    /// Writes the film and waits for it.
    pub(super) fn render_film(&mut self, request: Request) -> Result<serde_json::Value, String> {
        let (fps, frames) = (self.plates.fps(), self.plates.frames());
        let mut filming = Filming::start(Plan::new(request, self.paint.dims, fps, frames)?);
        let result = loop {
            let step = filming.step(&mut self.plates, &self.device, &self.queue, &mut self.paint);
            if let Some(result) = step {
                break result;
            }
            let _ = self.device.poll(wgpu::Maintain::Wait);
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        self.plates.peek(None);
        result
    }
}
