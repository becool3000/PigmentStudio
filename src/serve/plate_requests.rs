//! Glass plates for agents that paint without the window.

use super::{BatchUndo, Checkpoint, ServeSession, StrokeUndo};
use crate::film_export::{Filming, Plan, Request};
use crate::{
    gpu::{Command, PaintGpu},
    in_betweens::{self, Painter, Studio as _},
    plates::{Easel, PerPlate, PlateRequest, Plates},
    recording::RecordedEvent,
    stroke_move::{Moved, StrokeMover},
};
use serde_json::Value;
use std::collections::VecDeque;

/// What a session keeps for each drawing besides its paint.
#[derive(Default)]
pub struct Progress {
    tile_state: bool,
    applied_len: usize,
    pub(super) checkpoints: Vec<Checkpoint>,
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

    fn restored(&mut self, recording: &mut super::Recording) {
        recording.ensure_stroke_ids();
        self.applied_len = recording.events.len();
        self.tile_state = recording.tile.unwrap_or(false);
    }

    fn open(_: &[bool], _: &[u8]) -> Self {
        Self::default()
    }
}

impl ServeSession {
    pub(super) fn open_project(&mut self, path: &std::path::Path) -> Result<Value, String> {
        // Decode all sections before replacing any part of the current film.
        let (meta, bytes) = crate::project::read_project(path)?;
        let dims = crate::gpu::CanvasDims::new(meta.canvas_width, meta.canvas_height);
        self.start_undo_boundary();
        self.book = None;
        self.checkpoints.clear();
        self.ink = None;
        self.plates = Plates::default();
        self.paint.drop_coats();
        self.paint.resize_canvas(dims);
        self.paint.metal_preview = crate::gpu::MetalPreview::Off;
        self.paint.reflection_only = false;
        meta.lighting.apply_to(&mut self.paint, true);
        self.paint.layers = meta.layers.into();
        self.tile_state = meta.tile;
        self.paint.tile = meta.tile;
        self.base_dir = path.parent().map(std::path::Path::to_owned);
        self.recording = meta.recording;
        self.recording.ensure_stroke_ids();
        self.applied_len = self.recording.events.len();
        let coats = meta
            .plates
            .and_then(|plates| self.plates.open(&self.device, &self.queue, plates));
        self.submit(&[Command::LoadProject(bytes), Command::SetCoats(coats)]);
        self.paint.clear_undo_history();
        self.run_plates(PlateRequest::List, None)
    }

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
        let mut reply = match request {
            PlateRequest::AddInBetweens(request) => self.add_in_betweens(&request)?,
            request => self.run(request)?,
        };
        self.revision += u64::from(changes);
        if reply.get("drawing_memory").is_none() {
            reply["drawing_memory"] = self.plates.memory();
        }
        if let Some(level) = reply["drawing_memory"]["warning_percent"].as_u64() {
            let advice = match level {
                95 => "Save a .pigment project before continuing.",
                85 => "Use holds, cycles or stream_film for eligible animations.",
                _ => "Check estimate_film before adding drawings.",
            };
            reply["warnings"] =
                serde_json::json!([format!("Drawing budget at least {level}% used. {advice}")]);
        }
        reply["revision"] = self.revision.into();
        Ok(reply)
    }

    fn add_in_betweens(&mut self, request: &in_betweens::Request) -> Result<Value, String> {
        let plan = self.plates.plan_in_betweens(request, &self.recording)?;
        let (drawing, plate) = (self.plates.drawing_id(), self.plates.active_id());
        let mut painter = Painter::new(plan, drawing, self.plates.frame() + 1, plate);
        let unmatched = loop {
            if let Some(result) = painter.step(self) {
                break result?;
            }
            let _ = self.device.poll(wgpu::Maintain::Wait);
        };
        let mut reply = self.run(PlateRequest::List)?;
        reply["in_betweens"] = painter.made.into();
        reply["strokes_in_one_pose_only"] = unmatched.into();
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
            if let Some(job) = &mut self.job {
                let (done, total) = filming.progress();
                if let Err(err) = job.check(done as usize, total as usize) {
                    self.plates.look_through(false);
                    break Err(err);
                }
            }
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

impl in_betweens::Studio for ServeSession {
    fn run(&mut self, request: PlateRequest) -> Result<Value, String> {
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
        result
    }

    fn on_easel(&self) -> (&str, usize) {
        (self.plates.drawing_id(), self.recording.events.len())
    }

    fn start(
        &self,
        mover: &mut StrokeMover,
        changes: Vec<(usize, RecordedEvent)>,
    ) -> Result<(), String> {
        mover.start(&self.paint, &self.recording, self.plates.start(), changes)
    }

    fn repaint(&self, mover: &mut StrokeMover) -> Result<Option<Moved>, String> {
        mover.step(&self.device, &self.queue, &self.paint)
    }

    fn put(&mut self, moved: Moved) {
        self.submit(&[moved.paste]);
        for (index, event) in moved.changes {
            self.recording.events[index] = event;
        }
    }

    fn way_back(&self, drawing: &str, frame: u32, plate: String) -> PlateRequest {
        self.plates.way_back(drawing, frame, plate)
    }
}
