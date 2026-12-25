//! The Move Stroke tool: pick a painted stroke, drag, bend or
//! delete it, and repaint around it.

use crate::{
    gpu::Surface,
    physical_rect,
    recording::{RecordedEvent, RecordedSample},
    stroke::Source,
    stroke_move::{
        bent, default_points, nearest_along, positions, shifted, stroke_at, BrushLog, Moved,
        StrokeMover,
    },
    studio_style, CanvasProjection, Studio,
};
use egui::{Pos2, Rect, Vec2};
use std::collections::HashMap;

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
    /// A click on the selected stroke adds a point.
    adding: bool,
    /// The bending points of strokes that were bent or got more points, as distances
    /// along the path. Other strokes have evenly spaced ones.
    points: HashMap<usize, Vec<f32>>,
    /// The pointer is on a button that acts on the selected stroke.
    pointing_at_button: bool,
    /// The points that belong to the running recalculation.
    new_points: Option<Vec<f32>>,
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
    points: Option<Vec<f32>>,
    log: BrushLog,
}

impl Drag {
    /// The changed path and the places of its points.
    fn apply(&self, samples: &[RecordedSample], points: &[f32]) -> (Vec<RecordedSample>, Vec<f32>) {
        match self.handle {
            Some(handle) => bent(samples, points, handle, self.by),
            None => (shifted(samples, self.by), points.to_vec()),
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
        self.points.retain(|index, _| *index < event_count);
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
            points: std::mem::take(&mut self.move_tool.points),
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
        let mut handle = self.move_tool.selected.and_then(|index| {
            let (samples, _) = self.path(index)?;
            positions(samples, &self.points(index))
                .into_iter()
                .map(|position| position.distance(point))
                .enumerate()
                .filter(|(_, distance)| *distance <= reach)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(handle, _)| handle)
        });
        if handle.is_none() && self.move_tool.adding {
            handle = self.add_point(point, reach);
        }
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

    /// Adds a point where `point` meets the selected stroke. Returns its number.
    fn add_point(&mut self, point: Pos2, reach: f32) -> Option<usize> {
        let index = self.move_tool.selected?;
        let (samples, diameter) = self.path(index)?;
        let (along, distance) = nearest_along(samples, point)?;
        if distance > reach.max(diameter * 0.5) {
            return None;
        }
        let mut points = self.points(index);
        let place = points.partition_point(|other| *other < along);
        points.insert(place, along);
        self.move_tool.points.insert(index, points);
        Some(place)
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
        if let Some((index, (samples, points))) = self.move_tool.selected.and_then(|index| {
            let (samples, _) = self.path(index)?;
            Some((index, drag.apply(samples, &self.points(index))))
        }) {
            self.move_tool.new_points = drag.handle.map(|_| points);
            self.recalculate(index, samples);
        }
    }

    /// Screen pixels for each canvas pixel.
    fn canvas_zoom(&self) -> f32 {
        self.canvas.map_or(1., |canvas| {
            (canvas.width() / self.paint.dims.width as f32).max(1e-3)
        })
    }

    fn can_edit_stroke(&self) -> bool {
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
        if let Some(index) = self.move_tool.selected.filter(|_| self.can_edit_stroke()) {
            self.move_tool.new_points = None;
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
        let mut adding = self.move_tool.adding;
        let add = ui
            .add_enabled_ui(adding || self.can_edit_stroke(), |ui| {
                ui.toggle_value(&mut adding, "Add point")
                    .on_hover_text(
                        "While this is on, click the selected stroke to put a point there. \
                         Close points bend a small part of the stroke.",
                    )
                    .on_disabled_hover_text("Turn on Move stroke and click a paint stroke first.")
            })
            .inner;
        self.move_tool.adding = adding;
        let delete = ui
            .add_enabled(self.can_edit_stroke(), egui::Button::new("Delete stroke"))
            .on_hover_text("Remove the selected stroke. Undo brings it back.")
            .on_disabled_hover_text("Turn on Move stroke and click a paint stroke first.");
        self.move_tool.pointing_at_button = add.hovered() || delete.hovered();
        if delete.clicked() {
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

    /// The bending points of a stroke, as distances along its path.
    fn points(&self, index: usize) -> Vec<f32> {
        match (self.move_tool.points.get(&index), self.path(index)) {
            (Some(points), _) => points.clone(),
            (None, Some((samples, diameter))) => default_points(samples, diameter),
            (None, None) => Vec::new(),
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
        let tool = &mut self.move_tool;
        let points = tool.points.get(&index).cloned();
        if let Some(new) = tool.new_points.take() {
            tool.points.insert(index, new);
        }
        let undo = MoveUndo {
            index,
            samples: std::mem::replace(path, samples),
            points,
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
        match undo.points {
            Some(points) => self.move_tool.points.insert(undo.index, points),
            None => self.move_tool.points.remove(&undo.index),
        };
        self.move_tool.log = undo.log;
        self.move_tool.mover.invalidate_from(undo.index);
    }

    /// Marks strokes as faintly as possible, so the paint stays visible: small dots for
    /// the points of the selected stroke, and a dashed line only for a path that a drag, a
    /// click or a button would change. Nothing shows while the pointer is elsewhere.
    pub(crate) fn move_tool_overlay(
        &self,
        painter: &egui::Painter,
        canvas: Rect,
        projection: Option<CanvasProjection>,
        pointer: Option<Pos2>,
    ) {
        let tool = &self.move_tool;
        let shown = pointer.is_some() || tool.drag.is_some() || tool.pointing_at_button;
        if !tool.on || !shown || tool.is_busy() {
            return;
        }
        let hovered = pointer
            .filter(|_| tool.drag.is_none())
            .and_then(|point| stroke_at(&self.recording, point));
        let size = Vec2::new(self.paint.dims.width as f32, self.paint.dims.height as f32);
        let on_screen = |point: Pos2| {
            let uv = point.to_vec2() / size;
            match projection {
                Some(projection) => projection.project(uv),
                None => canvas.min + uv * canvas.size(),
            }
        };
        // Light beside dark, so the marks show on any paint.
        let light = |alpha| egui::Color32::from_white_alpha(alpha);
        let dark = |alpha| egui::Color32::from_black_alpha(alpha);
        let draw = |samples: &[RecordedSample]| {
            let mut points: Vec<_> = samples
                .iter()
                .map(|sample| on_screen(Pos2::new(sample.x, sample.y)))
                .collect();
            points.dedup_by(|next, kept| next.distance(*kept) < 2.);
            if let [point] = points[..] {
                painter.circle_stroke(point, 6., egui::Stroke::new(1., dark(90)));
                painter.circle_stroke(point, 7., egui::Stroke::new(1., light(110)));
                return;
            }
            for (width, color) in [(2., dark(60)), (1., light(130))] {
                let stroke = egui::Stroke::new(width, color);
                painter.extend(egui::Shape::dashed_line(&points, stroke, 5., 7.));
            }
        };

        if let Some((samples, _)) = hovered
            .filter(|index| Some(*index) != tool.selected)
            .and_then(|index| self.path(index))
        {
            draw(samples);
        }
        let Some((index, (samples, _))) = tool
            .selected
            .and_then(|index| Some((index, self.path(index)?)))
        else {
            return;
        };
        let places = self.points(index);
        let mut points = positions(samples, &places);
        let changed = tool.drag.map(|drag| {
            for (index, point) in points.iter_mut().enumerate() {
                if drag.handle.is_none_or(|handle| handle == index) {
                    *point += drag.by;
                }
            }
            drag.apply(samples, &places).0
        });
        if changed.is_some() || tool.pointing_at_button {
            draw(changed.as_deref().unwrap_or(samples));
        }
        let pointer = pointer.map(on_screen);
        for (index, point) in points.into_iter().enumerate() {
            let point = on_screen(point);
            let near = match tool.drag {
                Some(drag) => drag.handle == Some(index),
                None => pointer.is_some_and(|at| at.distance(point) <= HANDLE_REACH),
            };
            let (radius, fill, ring) = if near {
                (4.5, light(220), dark(170))
            } else {
                (2., light(130), dark(90))
            };
            painter.circle(point, radius, fill, egui::Stroke::new(1., ring));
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
                     to bend it. Add point puts more points where you click. Undo puts it back.",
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
