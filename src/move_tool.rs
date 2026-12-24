//! The Move Stroke tool: pick a painted stroke, drag it, and repaint around it.

use crate::{
    gpu::Surface,
    physical_rect,
    recording::{RecordedEvent, RecordedSample},
    stroke::Source,
    stroke_move::{shifted, stroke_at, BrushLog, Moved, StrokeMover},
    studio_style, CanvasProjection, Studio,
};
use egui::{Pos2, Rect, Vec2};

/// Shorter drags, in canvas pixels, only select the stroke.
const SMALLEST_MOVE: f32 = 1.;

#[derive(Default)]
pub struct MoveTool {
    pub on: bool,
    /// The brush states that let strokes be repainted. Kept even while the tool is off.
    pub log: BrushLog,
    remix: bool,
    selected: Option<usize>,
    drag: Option<Drag>,
    mover: StrokeMover,
    /// The number of events the running recalculation knows about.
    known_events: usize,
}

#[derive(Clone, Copy)]
struct Drag {
    source: Source,
    from: Pos2,
    by: Vec2,
}

/// What undoing a move brings back besides the canvas.
pub struct MoveUndo {
    index: usize,
    samples: Vec<RecordedSample>,
    log: BrushLog,
}

impl MoveTool {
    /// Forgets the old painting. The tool stays on or off.
    pub fn reset(&mut self) {
        *self = Self {
            on: self.on,
            remix: self.remix,
            ..Default::default()
        };
    }

    pub fn is_busy(&self) -> bool {
        self.mover.progress().is_some()
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }

    /// Call after undo removed the events from `event_count` on.
    pub fn undone(&mut self, event_count: usize) {
        self.log.truncate(event_count);
        self.mover.invalidate_from(event_count);
        self.selected = self.selected.filter(|index| *index < event_count);
    }
}

impl Studio {
    pub(crate) fn set_move_tool(&mut self, on: bool) {
        self.end_stroke();
        // Turning the tool off also frees its copy of the canvas.
        self.move_tool = MoveTool {
            on,
            log: std::mem::take(&mut self.move_tool.log),
            remix: self.move_tool.remix,
            ..Default::default()
        };
        if on {
            self.note_tool = false;
            self.workbench.sampling = false;
            self.workbench_status = "Drag a paint stroke on the canvas to move it.".into();
        } else {
            self.workbench_status.clear();
        }
        self.window.request_redraw();
    }

    pub(crate) fn grab_stroke(&mut self, source: Source, point: Pos2) {
        self.move_tool.selected = stroke_at(&self.recording, point);
        self.move_tool.drag = self.move_tool.selected.map(|_| Drag {
            source,
            from: point,
            by: Vec2::ZERO,
        });
        if self.move_tool.selected.is_none() {
            self.workbench_status = "There is no movable paint stroke there.".into();
        }
        self.window.request_redraw();
    }

    /// Returns true when the pointer is dragging a stroke.
    pub(crate) fn drag_stroke(&mut self, source: Source, position: Pos2) -> bool {
        let Some(mut drag) = self.move_tool.drag.filter(|drag| drag.source == source) else {
            return false;
        };
        if let Some(point) = self.to_surface(Surface::Canvas, position) {
            drag.by = point - drag.from;
            self.move_tool.drag = Some(drag);
            self.window.request_redraw();
        }
        true
    }

    pub(crate) fn drop_stroke(&mut self, source: Source) {
        let Some(drag) = self.move_tool.drag.filter(|drag| drag.source == source) else {
            return;
        };
        self.move_tool.drag = None;
        self.window.request_redraw();
        if drag.by.length() < SMALLEST_MOVE {
            return;
        }
        if let Some((index, samples)) = self
            .move_tool
            .selected
            .and_then(|index| Some((index, shifted(self.path(index)?, drag.by))))
        {
            self.recalculate(index, samples);
        }
    }

    fn path(&self, index: usize) -> Option<&[RecordedSample]> {
        match self.recording.events.get(index)? {
            RecordedEvent::Stroke { samples, .. } => Some(samples),
            _ => None,
        }
    }

    fn recalculate(&mut self, index: usize, samples: Vec<RecordedSample>) {
        let tool = &mut self.move_tool;
        tool.known_events = self.recording.events.len();
        let started = tool.mover.start(
            &self.device,
            &self.paint,
            &self.recording,
            &tool.log,
            (index, samples),
            tool.remix,
        );
        self.workbench_status = started.err().unwrap_or_default();
    }

    /// Does a frame's share of the recalculation.
    pub(crate) fn advance_move(&mut self) {
        if !self.move_tool.is_busy() {
            return;
        }
        self.window.request_redraw();
        // Waiting changes must reach the canvas first.
        if !self.commands.is_empty() || !self.replay_queue.is_empty() {
            return;
        }
        let step = (self.move_tool.mover).step(&self.device, &self.queue, &self.paint);
        let moved = match step {
            Ok(Some(moved)) => moved,
            Ok(None) => return,
            Err(message) => {
                self.workbench_status = message;
                return;
            }
        };
        if self.move_tool.known_events != self.recording.events.len() {
            // The painting changed meanwhile, for example because it was dried.
            self.recalculate(moved.index, moved.samples);
            return;
        }
        self.finish_move(moved);
    }

    fn finish_move(&mut self, moved: Moved) {
        let Moved {
            index,
            samples,
            paste,
            log,
        } = moved;
        self.snapshot_with_label(Some("move"));
        let Some(RecordedEvent::Stroke { samples: path, .. }) =
            self.recording.events.get_mut(index)
        else {
            return;
        };
        let undo = MoveUndo {
            index,
            samples: std::mem::replace(path, samples),
            log: std::mem::replace(&mut self.move_tool.log, log),
        };
        if let Some(mark) = self.undo_marks.last_mut() {
            mark.moved = Some(undo);
        }
        self.commands.push(paste);
    }

    pub(crate) fn undo_move(&mut self, undo: MoveUndo) {
        if let Some(RecordedEvent::Stroke { samples, .. }) =
            self.recording.events.get_mut(undo.index)
        {
            *samples = undo.samples;
        }
        self.move_tool.log = undo.log;
        self.move_tool.mover.invalidate_from(undo.index);
    }

    /// Outlines the stroke under the pointer, or the dragged one in its new place.
    pub(crate) fn move_tool_overlay(
        &self,
        painter: &egui::Painter,
        canvas: Rect,
        projection: Option<CanvasProjection>,
        pointer: Option<Pos2>,
    ) {
        let tool = &self.move_tool;
        if !tool.on {
            return;
        }
        let hovered = pointer
            .filter(|_| tool.drag.is_none() && !tool.is_busy())
            .and_then(|point| stroke_at(&self.recording, point));
        let Some(index) = hovered.or(tool.selected) else {
            return;
        };
        let Some(RecordedEvent::Stroke {
            samples, diameter, ..
        }) = self.recording.events.get(index)
        else {
            return;
        };
        let size = Vec2::new(self.paint.dims.width as f32, self.paint.dims.height as f32);
        let by = tool.drag.map_or(Vec2::ZERO, |drag| drag.by);
        let on_screen = |by: Vec2| -> Vec<Pos2> {
            samples
                .iter()
                .map(|sample| {
                    let uv = (Vec2::new(sample.x, sample.y) + by) / size;
                    match projection {
                        Some(projection) => projection.project(uv),
                        None => canvas.min + uv * canvas.size(),
                    }
                })
                .collect()
        };
        let width = (diameter * canvas.width() / size.x).max(3.);
        let draw = |points: Vec<Pos2>, stroke: egui::Stroke| {
            if let [point] = points[..] {
                painter.circle_stroke(point, width * 0.5, stroke);
            } else {
                painter.add(egui::Shape::line(points, stroke));
            }
        };
        if by != Vec2::ZERO {
            draw(
                on_screen(Vec2::ZERO),
                egui::Stroke::new(1.5, egui::Color32::GRAY),
            );
            let shade = studio_style::TEAL.gamma_multiply(0.35);
            draw(on_screen(by), egui::Stroke::new(width, shade));
        }
        draw(on_screen(by), egui::Stroke::new(2., studio_style::TEAL));
    }

    pub(crate) fn move_tool_ui(&mut self, ctx: &egui::Context) {
        if !self.move_tool.on {
            return;
        }
        let mut open = true;
        let mut done = false;
        let corner = self.viewport.map_or(Pos2::ZERO, |viewport| {
            (viewport.min.to_vec2() / ctx.pixels_per_point()).to_pos2()
        });
        let progress = self.move_tool.mover.progress();
        let window = egui::Window::new("Move Stroke (test)")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(corner + Vec2::splat(12.))
            .show(ctx, |ui| {
                ui.set_width(230.);
                ui.label("Drag a paint stroke to move it. Undo puts it back.");
                ui.add_enabled(
                    progress.is_none(),
                    egui::Checkbox::new(&mut self.move_tool.remix, "Remix everything after it"),
                )
                .on_hover_text(
                    "Off: other strokes keep the paint their brush carried, so the painting \
                     stays close to how it looked. On: repaints as if the stroke had always \
                     been there.",
                );
                if let Some(progress) = progress {
                    ui.add(egui::ProgressBar::new(progress).text("Recalculating…"));
                }
                if !self.workbench_status.is_empty() {
                    ui.weak(&self.workbench_status);
                }
                done = ui.button("Done").clicked();
            });
        if let Some(window) = window {
            self.overlay = Some(physical_rect(ctx, window.response.rect));
        }
        if done || !open {
            self.set_move_tool(false);
        }
    }
}
