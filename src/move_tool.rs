//! The Move Stroke tool: pick a painted stroke, drag, bend or
//! delete it, and repaint around it.

use crate::{
    gpu::Surface,
    physical_rect,
    recording::{RecordedEvent, RecordedSample},
    stroke::Source,
    stroke_move::{bent, handles, shifted, stroke_at, BrushLog, Moved, StrokeMover},
    studio_style, CanvasProjection, Studio,
};
use egui::{Pos2, Rect, Vec2};

/// Shorter drags, in screen pixels, only select the stroke.
const SMALLEST_MOVE: f32 = 4.;
/// How close to a handle, in points on screen, the pointer grabs it.
const HANDLE_REACH: f32 = 12.;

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
    /// Bends the stroke at this handle instead of moving all of it.
    handle: Option<usize>,
    from: Pos2,
    by: Vec2,
}

/// What undoing a move brings back besides the canvas.
pub struct MoveUndo {
    index: usize,
    samples: Vec<RecordedSample>,
    log: BrushLog,
}

impl Drag {
    fn path(&self, samples: &[RecordedSample], diameter: f32) -> Vec<RecordedSample> {
        match self.handle {
            Some(handle) => bent(samples, diameter, handle, self.by),
            None => shifted(samples, self.by),
        }
    }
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
            self.workbench_status =
                "Drag a paint stroke to move it. Click one to select it.".into();
        } else {
            self.workbench_status.clear();
        }
        self.window.request_redraw();
    }

    pub(crate) fn grab_stroke(&mut self, source: Source, point: Pos2) {
        let reach = HANDLE_REACH * self.window.scale_factor() as f32 / self.canvas_zoom();
        let handle = (self.move_tool.selected)
            .and_then(|index| self.path(index))
            .and_then(|(samples, diameter)| {
                let distances = handles(samples, diameter)
                    .into_iter()
                    .map(|handle| handle.distance(point));
                distances
                    .enumerate()
                    .filter(|(_, distance)| *distance <= reach)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(handle, _)| handle)
            });
        if handle.is_none() {
            self.move_tool.selected = stroke_at(&self.recording, point);
        }
        self.move_tool.drag = self.move_tool.selected.map(|_| Drag {
            source,
            handle,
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
        if drag.by.length() * self.canvas_zoom() < SMALLEST_MOVE {
            return;
        }
        if let Some((index, samples)) = self.move_tool.selected.and_then(|index| {
            let (samples, diameter) = self.path(index)?;
            Some((index, drag.path(samples, diameter)))
        }) {
            self.recalculate(index, samples);
        }
    }

    /// Screen pixels for each canvas pixel.
    fn canvas_zoom(&self) -> f32 {
        self.canvas.map_or(1., |canvas| {
            (canvas.width() / self.paint.dims.width as f32).max(1e-3)
        })
    }

    fn can_delete_stroke(&self) -> bool {
        self.move_tool.on
            && self.move_tool.selected.is_some()
            && self.move_tool.drag.is_none()
            && !self.move_tool.is_busy()
            && !self.restoring_undo
            && self.replay_queue.is_empty()
    }

    /// Repaints as if the selected stroke never touched the canvas.
    ///
    /// Its event stays in the recording without a path, so later events keep their places.
    fn delete_stroke(&mut self) {
        if let Some(index) = self.move_tool.selected.filter(|_| self.can_delete_stroke()) {
            self.recalculate(index, Vec::new());
        }
    }

    /// The buttons below the canvas tilt and light controls.
    pub(crate) fn move_tool_buttons(&mut self, ui: &mut egui::Ui) {
        if ui
            .selectable_label(self.move_tool.on, "Move stroke")
            .on_hover_text(
                "Drag a finished paint stroke to a new place. Click one to select it, then \
                 pull its points to bend it.",
            )
            .clicked()
        {
            self.set_move_tool(!self.move_tool.on);
        }
        if ui
            .add_enabled(self.can_delete_stroke(), egui::Button::new("Delete stroke"))
            .on_hover_text("Remove the selected stroke. Undo brings it back.")
            .on_disabled_hover_text("Turn on Move stroke and click a paint stroke first.")
            .clicked()
        {
            self.delete_stroke();
        }
    }

    /// The path and brush diameter of a recorded stroke.
    fn path(&self, index: usize) -> Option<(&[RecordedSample], f32)> {
        match self.recording.events.get(index)? {
            RecordedEvent::Stroke {
                samples, diameter, ..
            } => Some((samples, *diameter)),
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
        let deleted = samples.is_empty();
        self.snapshot_with_label(Some(if deleted { "delete" } else { "move" }));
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
        if deleted {
            self.move_tool.selected = None;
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

    /// Outlines the stroke under the pointer and marks the selected one, which a drag
    /// shows in its new place.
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
        let size = Vec2::new(self.paint.dims.width as f32, self.paint.dims.height as f32);
        let on_screen = |point: Pos2| {
            let uv = point.to_vec2() / size;
            match projection {
                Some(projection) => projection.project(uv),
                None => canvas.min + uv * canvas.size(),
            }
        };
        let draw = |samples: &[RecordedSample], stroke: egui::Stroke, radius: f32| {
            let points: Vec<_> = samples
                .iter()
                .map(|sample| on_screen(Pos2::new(sample.x, sample.y)))
                .collect();
            if let [point] = points[..] {
                painter.circle_stroke(point, radius, stroke);
            } else {
                painter.add(egui::Shape::line(points, stroke));
            }
        };
        let width = |diameter: f32| (diameter * canvas.width() / size.x).max(3.);
        let outline = egui::Stroke::new(2., studio_style::TEAL);

        if let Some((samples, diameter)) = hovered
            .filter(|index| Some(*index) != tool.selected)
            .and_then(|index| self.path(index))
        {
            draw(samples, outline, width(diameter) * 0.5);
        }
        let Some((samples, diameter)) = tool.selected.and_then(|index| self.path(index)) else {
            return;
        };
        let width = width(diameter);
        let mut points = handles(samples, diameter);
        let changed = tool.drag.map(|drag| {
            for (index, point) in points.iter_mut().enumerate() {
                if drag.handle.is_none_or(|handle| handle == index) {
                    *point += drag.by;
                }
            }
            let before = egui::Stroke::new(1.5, egui::Color32::GRAY);
            draw(samples, before, width * 0.5);
            drag.path(samples, diameter)
        });
        let samples = changed.as_deref().unwrap_or(samples);
        let shade = studio_style::TEAL.gamma_multiply(0.35);
        draw(samples, egui::Stroke::new(width, shade), width * 0.5);
        draw(samples, outline, width * 0.5);
        if !tool.is_busy() {
            for point in points {
                painter.circle(on_screen(point), 5., egui::Color32::WHITE, outline);
            }
        }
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
                ui.label(
                    "Drag a paint stroke to move it. Click one to select it, then pull a point \
                     to bend it or choose Delete stroke. Undo puts it back.",
                );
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
