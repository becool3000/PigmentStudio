//! The Move strokes tool: pick painted strokes, then drag, bend, turn, scale, name or
//! delete them, and repaint around them.

use crate::{
    gpu::Surface,
    live_agent::{StrokeJob, StrokeRequest},
    physical_rect,
    recording::{RecordedEvent, RecordedSample},
    serve::stroke_changes::{self, StrokeChange},
    stroke::Source,
    stroke_move::{bent, default_points, nearest_along, positions, stroke_at, Moved, StrokeMover},
    stroke_parts::{self, Frame, Transform},
    CanvasProjection, Studio,
};
use egui::{Pos2, Rect, Vec2};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::mpsc::SyncSender};

const AGENT_CHANGE_LABEL: &str = "agent change";

/// Shorter drags, in screen pixels, only select the stroke.
const SMALLEST_MOVE: f32 = 4.;
/// How close to a handle, in points on screen, the pointer grabs it.
const HANDLE_REACH: f32 = 12.;
/// How far the turning handle stays off the paint, in points on screen.
const TURN_GAP: f32 = 24.;
/// More dashed paths than this hide the paint and slow the window down.
const MOST_OUTLINES: usize = 40;
const MOST_HOVERED: usize = 12;

/// Where people put the handles of their strokes.
#[derive(Clone, Default)]
pub struct Handles {
    /// The bending points of strokes that were bent or got more points, as distances
    /// along the path. Other strokes have evenly spaced ones.
    points: HashMap<usize, Vec<f32>>,
    /// What several strokes turn around. The middle otherwise.
    pivots: HashMap<Vec<usize>, Pos2>,
}

impl Handles {
    /// Forgets the handles of strokes that moved without them.
    pub fn forget(&mut self, strokes: &[usize]) {
        self.points.retain(|index, _| !strokes.contains(index));
        (self.pivots).retain(|part, _| !part.iter().any(|index| strokes.contains(index)));
    }
}

#[derive(Default)]
pub struct MoveTool {
    pub on: bool,
    /// Places in the recording, in order.
    selected: Vec<usize>,
    drag: Option<Drag>,
    lasso: Option<Lasso>,
    mover: StrokeMover,
    /// Clicks and loops add to the selection.
    more: bool,
    /// A click on the selected stroke adds a point.
    adding: bool,
    handles: Handles,
    /// The name being typed for the selected strokes.
    name: String,
    /// The pointer is on a button that acts on the selected strokes.
    pointing_at_button: bool,
    /// What the running recalculation does to the handles.
    after: After,
    /// The number of events the running recalculation knows about.
    known_events: usize,
    /// The agent waiting for the running recalculation.
    agent: Option<AgentChange>,
}

#[derive(Default)]
enum After {
    #[default]
    Forget,
    Bent(Vec<f32>),
    Transformed(Transform),
}

struct AgentChange {
    /// Names the changed strokes.
    reply: Value,
    complete: SyncSender<Result<Value, String>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Grip {
    /// Bends the stroke at this point.
    Point(usize),
    Strokes,
    Turn,
    Size,
    Pivot,
}

#[derive(Clone, Copy)]
struct Drag {
    source: Source,
    grip: Grip,
    from: Pos2,
    to: Pos2,
    /// The strokes were selected by the same press.
    fresh: bool,
}

/// A loop drawn around strokes to select them.
struct Lasso {
    source: Source,
    more: bool,
    outline: Vec<Pos2>,
}

/// What undoing a change brings back besides the canvas.
pub struct MoveUndo {
    strokes: Vec<Unchanged>,
    pivots: HashMap<Vec<usize>, Pos2>,
}

struct Unchanged {
    index: usize,
    event: RecordedEvent,
    points: Option<Vec<f32>>,
}

impl Drag {
    fn by(&self) -> Vec2 {
        self.to - self.from
    }

    /// What the drag does to the strokes, except for bending them.
    fn transform(&self, pivot: Pos2) -> Transform {
        let mut transform = Transform {
            pivot,
            turn_deg: 0.,
            scale: 1.,
            by: Vec2::ZERO,
        };
        let (from, to) = (self.from - pivot, self.to - pivot);
        match self.grip {
            Grip::Strokes => transform.by = self.by(),
            Grip::Turn if from.length().min(to.length()) > 1. => {
                let turn = (to.angle() - from.angle()).to_degrees();
                transform.turn_deg = (turn + 180.).rem_euclid(360.) - 180.;
            }
            Grip::Size if from.length() > 1. => {
                transform.scale = (to.length() / from.length()).clamp(0.05, 20.);
            }
            _ => {}
        }
        transform
    }
}

fn is_deleted(event: &RecordedEvent) -> bool {
    stroke_parts::path(event).is_some_and(|(samples, _)| samples.is_empty())
}

impl MoveTool {
    /// Forgets the old painting. The tool stays on or off.
    pub fn reset(&mut self) {
        *self = Self {
            on: self.on,
            ..Default::default()
        };
    }

    pub fn forget_handles(&mut self, strokes: &[usize]) {
        self.handles.forget(strokes);
    }

    pub fn take_handles(&mut self) -> Handles {
        std::mem::take(&mut self.handles)
    }

    pub fn put_handles(&mut self, handles: Handles) {
        self.handles = handles;
    }

    pub fn is_busy(&self) -> bool {
        self.mover.progress().is_some()
    }

    pub fn is_busy_for_agent(&self) -> bool {
        self.agent.is_some()
    }

    /// Stops an unfinished change by an agent that lost the brush. The painting stays as it was.
    pub fn release_agent(&mut self) {
        if let Some(agent) = self.agent.take() {
            self.mover.invalidate_from(usize::MAX);
            let _ = agent.complete.send(Err(
                "Studio took the brush back first. Nothing was changed.".into(),
            ));
        }
        if !self.on {
            self.mover = Default::default();
        }
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
        self.lasso = None;
    }

    /// Call after undo removed the events from `event_count` on.
    pub fn undone(&mut self, event_count: usize) {
        self.mover.invalidate_from(event_count);
        self.selected.retain(|index| *index < event_count);
        self.handles.points.retain(|index, _| *index < event_count);
        (self.handles.pivots).retain(|strokes, _| strokes.iter().all(|index| *index < event_count));
    }
}

impl Studio {
    pub(crate) fn set_move_tool(&mut self, on: bool) {
        self.end_stroke();
        // Turning the tool off also frees its copy of the canvas.
        self.move_tool = MoveTool {
            on,
            handles: self.move_tool.take_handles(),
            ..Default::default()
        };
        if on {
            self.leave_plate_tools();
            self.note_tool = false;
            self.workbench.sampling = false;
            self.workbench_status = if self.agent_attachment.is_some() {
                "Click a paint stroke to show it to your agent.".into()
            } else {
                "Click a stroke, or draw a loop around several.".into()
            };
        } else {
            self.workbench_status.clear();
        }
        self.window.request_redraw();
    }

    fn select_strokes(&mut self, strokes: Vec<usize>) {
        let name = stroke_parts::name_of(&self.recording, &strokes);
        self.move_tool.name = name.unwrap_or_default().to_owned();
        self.move_tool.selected = strokes;
        self.window.request_redraw();
    }

    fn adds_to_selection(&self) -> bool {
        self.move_tool.more || self.egui_state.egui_input().modifiers.ctrl
    }

    /// Selects the part below the pointer, or only the stroke if its part is selected.
    fn click_strokes(&mut self, point: Pos2, more: bool) {
        let mut selected = self.move_tool.selected.clone();
        self.workbench_status.clear();
        let Some(hit) = stroke_at(&self.recording, point) else {
            if !more {
                self.select_strokes(Vec::new());
            }
            self.workbench_status = "There is no movable paint stroke there.".into();
            return;
        };
        let part = stroke_parts::part_with(&self.recording, hit);
        if !more {
            let narrow = selected.len() > 1 && selected.contains(&hit);
            selected = if narrow { vec![hit] } else { part };
        } else if part.iter().all(|index| selected.contains(index)) {
            selected.retain(|index| !part.contains(index));
        } else {
            selected.extend(part);
            selected.sort_unstable();
            selected.dedup();
        }
        self.select_strokes(selected);
    }

    pub(crate) fn grab_stroke(&mut self, source: Source, point: Pos2) {
        self.window.request_redraw();
        let more = self.adds_to_selection();
        let lasso = Lasso {
            source,
            more,
            outline: vec![point],
        };
        if more {
            self.move_tool.lasso = Some(lasso);
            return;
        }
        let reach = HANDLE_REACH * self.pixels_per_point();
        let mut grip = self.grip_at(point, reach);
        if grip.is_none() && self.move_tool.adding {
            grip = self.add_point(point, reach).map(Grip::Point);
        }
        let mut fresh = false;
        let grip = match grip {
            Some(grip) => grip,
            None => {
                let Some(hit) = stroke_at(&self.recording, point) else {
                    self.move_tool.lasso = Some(lasso);
                    return;
                };
                if !self.move_tool.selected.contains(&hit) {
                    self.click_strokes(point, false);
                    fresh = true;
                }
                Grip::Strokes
            }
        };
        self.move_tool.drag = Some(Drag {
            source,
            grip,
            from: point,
            to: point,
            fresh,
        });
    }

    /// The handle within reach of the pointer.
    fn grip_at(&self, point: Pos2, reach: f32) -> Option<Grip> {
        let grips: Vec<(Grip, Pos2)> = match self.move_tool.selected[..] {
            [index] => {
                let (samples, _) = self.path(index)?;
                positions(samples, &self.points(index))
                    .into_iter()
                    .enumerate()
                    .map(|(number, position)| (Grip::Point(number), position))
                    .collect()
            }
            _ => {
                let frame = self.frame()?;
                let corners = frame.corners.map(|corner| (Grip::Size, corner));
                let others = [(Grip::Turn, frame.turn), (Grip::Pivot, frame.pivot)];
                corners.into_iter().chain(others).collect()
            }
        };
        grips
            .into_iter()
            .map(|(grip, position)| (grip, position.distance(point)))
            .filter(|(_, distance)| *distance <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(grip, _)| grip)
    }

    /// The handles around several selected strokes.
    fn frame(&self) -> Option<Frame> {
        let selected = &self.move_tool.selected;
        if selected.len() < 2 {
            return None;
        }
        let area = selected
            .iter()
            .filter_map(|index| self.path(*index))
            .map(|(samples, diameter)| stroke_parts::bounds(samples.iter()).expand(diameter * 0.5))
            .reduce(Rect::union)?;
        let size = Vec2::new(self.paint.dims.width as f32, self.paint.dims.height as f32);
        let pivot = self.move_tool.handles.pivots.get(selected).copied();
        let gap = TURN_GAP * self.pixels_per_point();
        Some(Frame::new(area, pivot, gap, size))
    }

    /// Shows an attached agent which strokes the person means, without changing them.
    pub(crate) fn point_out_stroke(&mut self, position: Pos2) {
        if !self.move_tool.on || self.move_tool.is_busy() {
            return;
        }
        if let Some(point) = self.to_surface(Surface::Canvas, position) {
            self.click_strokes(point, self.adds_to_selection());
        }
    }

    /// Adds a point where `point` meets the selected stroke. Returns its number.
    fn add_point(&mut self, point: Pos2, reach: f32) -> Option<usize> {
        let [index] = self.move_tool.selected[..] else {
            return None;
        };
        let (samples, diameter) = self.path(index)?;
        let (along, distance) = nearest_along(samples, point)?;
        if distance > reach.max(diameter * 0.5) {
            return None;
        }
        let mut points = self.points(index);
        let place = points.partition_point(|other| *other < along);
        points.insert(place, along);
        self.move_tool.handles.points.insert(index, points);
        Some(place)
    }

    /// Returns true when the pointer is dragging strokes or drawing a loop.
    pub(crate) fn drag_stroke(&mut self, source: Source, position: Pos2) -> bool {
        let point = self.to_surface(Surface::Canvas, position);
        let spacing = self.pixels_per_point() * 2.;
        let tool = &mut self.move_tool;
        if let Some(lasso) = tool.lasso.as_mut().filter(|lasso| lasso.source == source) {
            let last = lasso.outline.last().copied();
            lasso.outline.extend(
                point.filter(|point| last.is_none_or(|last| last.distance(*point) >= spacing)),
            );
        } else if let Some(drag) = tool.drag.as_mut().filter(|drag| drag.source == source) {
            drag.to = point.unwrap_or(drag.to);
        } else {
            return false;
        }
        self.window.request_redraw();
        true
    }

    pub(crate) fn drop_stroke(&mut self, source: Source) {
        if let Some(lasso) = (self.move_tool.lasso).take_if(|lasso| lasso.source == source) {
            self.close_lasso(lasso);
        }
        let Some(drag) = (self.move_tool.drag).take_if(|drag| drag.source == source) else {
            return;
        };
        self.window.request_redraw();
        if drag.by().length() * self.canvas_zoom() < SMALLEST_MOVE {
            if drag.grip == Grip::Strokes && !drag.fresh {
                self.click_strokes(drag.from, false);
            }
            return;
        }
        let selected = self.move_tool.selected.clone();
        if let Grip::Point(point) = drag.grip {
            let [index] = selected[..] else {
                return;
            };
            if let Some((samples, _)) = self.path(index) {
                let (path, points) = bent(samples, &self.points(index), point, drag.by());
                self.change_strokes(After::Bent(points), |event| {
                    if let RecordedEvent::Stroke { samples, .. } = event {
                        samples.clone_from(&path);
                    }
                });
            }
            return;
        }
        let pivot = self.frame().map_or(drag.from, |frame| frame.pivot);
        if drag.grip == Grip::Pivot {
            let pivots = &mut self.move_tool.handles.pivots;
            pivots.insert(selected, pivot + drag.by());
            return;
        }
        let transform = drag.transform(pivot);
        self.change_strokes(After::Transformed(transform), |event| {
            transform.apply(event);
        });
    }

    fn close_lasso(&mut self, lasso: Lasso) {
        let size = Rect::from_points(&lasso.outline).size();
        if size.length() * self.canvas_zoom() < SMALLEST_MOVE {
            return self.click_strokes(lasso.outline[0], lasso.more);
        }
        let mut selected = stroke_parts::strokes_inside(&self.recording, &lasso.outline);
        self.workbench_status = match selected.len() {
            0 => "No paint stroke lies mostly inside that loop.".into(),
            _ => String::new(),
        };
        if lasso.more {
            selected.extend(&self.move_tool.selected);
            selected.sort_unstable();
            selected.dedup();
        }
        self.select_strokes(selected);
    }

    /// Canvas pixels for each point on screen.
    fn pixels_per_point(&self) -> f32 {
        self.window.scale_factor() as f32 / self.canvas_zoom()
    }

    /// Screen pixels for each canvas pixel.
    fn canvas_zoom(&self) -> f32 {
        self.canvas.map_or(1., |canvas| {
            (canvas.width() / self.paint.dims.width as f32).max(1e-3)
        })
    }

    fn can_edit_stroke(&self) -> bool {
        self.move_tool.on
            && !self.move_tool.selected.is_empty()
            && self.move_tool.drag.is_none()
            && self.move_tool.lasso.is_none()
            && !self.move_tool.is_busy()
            && self.agent_attachment.is_none()
            && !self.restoring_undo
            && self.replay_queue.is_empty()
    }

    /// Repaints as if the selected strokes never touched the canvas.
    ///
    /// Their events stay in the recording without a path, so later events keep their places.
    fn delete_strokes(&mut self) {
        if self.can_edit_stroke() {
            self.change_strokes(After::Forget, |event| match event {
                RecordedEvent::Stroke { samples, .. } | RecordedEvent::Splatter { samples, .. } => {
                    samples.clear()
                }
                _ => {}
            });
        }
    }

    /// Makes the selected strokes a part, or takes them out of theirs. Undo takes it back.
    fn name_part(&mut self, name: Option<&str>) {
        if !self.can_edit_stroke() {
            return;
        }
        self.snapshot_with_label(Some("naming"));
        let handles = &self.move_tool.handles;
        let strokes = (self.move_tool.selected.iter())
            .map(|index| Unchanged {
                index: *index,
                event: self.recording.events[*index].clone(),
                points: handles.points.get(index).cloned(),
            })
            .collect();
        let pivots = handles.pivots.clone();
        if let Some(mark) = self.undo_marks.last_mut() {
            mark.moved = Some(MoveUndo { strokes, pivots });
        }
        let mut selected = self.move_tool.selected.clone();
        for index in &selected {
            stroke_parts::set_group(&mut self.recording.events[*index], name);
        }
        if name.is_some() {
            // The name may belong to a part that these strokes joined.
            selected = stroke_parts::part_with(&self.recording, selected[0]);
        }
        self.document.changed();
        self.select_strokes(selected);
    }

    /// The buttons below the canvas tilt and light controls.
    pub(crate) fn move_tool_buttons(&mut self, ui: &mut egui::Ui) {
        let help = if self.agent_attachment.is_some() {
            "Click finished paint strokes to show your agent which ones you mean."
        } else {
            "Click a finished paint stroke or draw a loop around several. Then drag, bend, \
             turn or scale them."
        };
        if ui
            .add_enabled(
                !self.move_tool.is_busy_for_agent(),
                egui::SelectableLabel::new(self.move_tool.on, "Move stroke"),
            )
            .on_hover_text(help)
            .clicked()
        {
            self.set_move_tool(!self.move_tool.on);
        }
        ui.add_enabled_ui(self.move_tool.on, |ui| {
            ui.toggle_value(&mut self.move_tool.more, "Select more")
                .on_hover_text(
                    "While this is on, clicks and loops add strokes. Click a selected one to \
                     take it out. Holding Ctrl does the same.",
                )
                .on_disabled_hover_text("Turn on Move stroke first.")
        });
        let single = self.move_tool.selected.len() == 1;
        let mut adding = self.move_tool.adding;
        let add = ui
            .add_enabled_ui(adding || (single && self.can_edit_stroke()), |ui| {
                ui.toggle_value(&mut adding, "Add point")
                    .on_hover_text(
                        "While this is on, click the selected stroke to put a point there. \
                         Close points bend a small part of the stroke.",
                    )
                    .on_disabled_hover_text("Turn on Move stroke and click one paint stroke first.")
            })
            .inner;
        self.move_tool.adding = adding;
        let delete = ui
            .add_enabled(self.can_edit_stroke(), egui::Button::new("Delete stroke"))
            .on_hover_text("Remove the selected strokes. Undo brings them back.")
            .on_disabled_hover_text("Turn on Move stroke and click a paint stroke first.");
        self.move_tool.pointing_at_button = add.hovered() || delete.hovered();
        if delete.clicked() {
            self.delete_strokes();
        }
    }

    /// The path and brush diameter of a recorded stroke.
    fn path(&self, index: usize) -> Option<(&[RecordedSample], f32)> {
        stroke_parts::path(self.recording.events.get(index)?)
    }

    /// The bending points of a stroke, as distances along its path.
    fn points(&self, index: usize) -> Vec<f32> {
        match (self.move_tool.handles.points.get(&index), self.path(index)) {
            (Some(points), _) => points.clone(),
            (None, Some((samples, diameter))) => default_points(samples, diameter),
            (None, None) => Vec::new(),
        }
    }

    /// Changes the selected strokes and starts to repaint, or says why that is impossible.
    fn change_strokes(&mut self, after: After, change: impl Fn(&mut RecordedEvent)) {
        let mut changes = Vec::new();
        for &index in &self.move_tool.selected {
            let Some(event) = self.recording.events.get(index) else {
                continue;
            };
            let mut event = event.clone();
            change(&mut event);
            if let Err(message) = stroke_changes::check_size(&event) {
                self.workbench_status = message;
                return;
            }
            changes.push((index, event));
        }
        self.move_tool.after = after;
        self.workbench_status = self.start_change(changes).err().unwrap_or_default();
    }

    pub(crate) fn start_change(
        &mut self,
        changes: Vec<(usize, RecordedEvent)>,
    ) -> Result<(), String> {
        let tool = &mut self.move_tool;
        tool.known_events = self.recording.events.len();
        tool.mover
            .start(&self.paint, &self.recording, self.plates.start(), changes)
    }

    /// Tells the person, or the agent that asked, why a change failed.
    fn change_failed(&mut self, message: String) {
        if let Some(agent) = self.move_tool.agent.take() {
            self.agent_status = "Agent stroke change refused.".into();
            let _ = agent.complete.send(Err(message));
        } else {
            self.workbench_status = message;
        }
    }

    /// Answers an attached agent. A change is answered once it shows on the canvas.
    pub(crate) fn run_stroke_job(&mut self, job: StrokeJob) {
        let result = match job.request {
            StrokeRequest::Read { target, samples } => {
                let selected = &self.move_tool.selected;
                stroke_changes::read(&self.recording.events, &target, selected, samples)
            }
            StrokeRequest::At { x, y, radius } => {
                Ok(json!({"hits": self.recording.strokes_at(x, y, radius)}))
            }
            StrokeRequest::Change(changes) => match self.start_agent_change(&changes) {
                Ok(reply) => {
                    self.move_tool.agent = Some(AgentChange {
                        reply,
                        complete: job.complete,
                    });
                    self.agent_status = "Agent is changing strokes…".into();
                    self.window.request_redraw();
                    return;
                }
                Err(message) => Err(message),
            },
            StrokeRequest::Undo => self.undo_agent_change(),
        };
        let _ = job.complete.send(result);
    }

    fn start_agent_change(&mut self, changes: &[StrokeChange]) -> Result<Value, String> {
        let mut events = self.recording.events.clone();
        let indexes = stroke_changes::apply_all(&mut events, changes, &self.move_tool.selected)?;
        let reply = json!({
            "changed": stroke_changes::changed_strokes(&self.recording.events, &indexes),
        });
        let changed = indexes
            .into_iter()
            .map(|index| (index, events[index].clone()))
            .collect();
        self.move_tool.after = After::Forget;
        self.start_change(changed)?;
        Ok(reply)
    }

    fn undo_agent_change(&mut self) -> Result<Value, String> {
        if self.slide_tool.can_undo()
            || self.undo_marks.last().and_then(|mark| mark.label) != Some(AGENT_CHANGE_LABEL)
            || self.gpu_undo_depth == 0
        {
            return Err("The last change to this painting is not an agent's stroke change.".into());
        }
        self.perform_undo();
        self.agent_status = "Agent took back its last stroke change.".into();
        self.window.request_redraw();
        Ok(json!({}))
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
            Err(message) => return self.change_failed(message),
        };
        if self.move_tool.known_events != self.recording.events.len() {
            // The painting changed meanwhile, for example because it was dried.
            if let Err(message) = self.start_change(moved.changes) {
                self.change_failed(message);
            }
            return;
        }
        self.finish_move(moved);
    }

    fn finish_move(&mut self, moved: Moved) {
        let agent = self.move_tool.agent.take();
        let all_deleted = moved.changes.iter().all(|(_, event)| is_deleted(event));
        let after = std::mem::take(&mut self.move_tool.after);
        self.snapshot_with_label(Some(match &after {
            _ if agent.is_some() => AGENT_CHANGE_LABEL,
            _ if all_deleted => "delete",
            After::Bent(_) => "bend",
            After::Transformed(transform) if transform.turn_deg != 0. => "turn",
            After::Transformed(transform) if transform.scale != 1. => "scale",
            _ => "move",
        }));
        let tool = &mut self.move_tool;
        let changed: Vec<_> = moved.changes.iter().map(|(index, _)| *index).collect();
        let pivots = tool.handles.pivots.clone();
        match &after {
            After::Transformed(transform) if changed.len() > 1 => {
                let pivot = transform.pivot + transform.by;
                tool.handles.pivots.insert(changed, pivot);
            }
            After::Transformed(_) | After::Bent(_) => {}
            // An agent may have moved only some of the strokes.
            After::Forget => (tool.handles.pivots)
                .retain(|strokes, _| !strokes.iter().any(|index| changed.contains(index))),
        }
        let mut strokes = Vec::new();
        for (index, event) in moved.changes {
            if is_deleted(&event) {
                tool.selected.retain(|selected| *selected != index);
            }
            let points = tool.handles.points.remove(&index);
            let new_points = match (&after, &points) {
                (After::Bent(new), _) => Some(new.clone()),
                (After::Transformed(transform), Some(points)) => {
                    Some(points.iter().map(|along| along * transform.scale).collect())
                }
                // They were distances along the old path.
                _ => None,
            };
            if let Some(new_points) = new_points {
                tool.handles.points.insert(index, new_points);
            }
            strokes.push(Unchanged {
                index,
                event: std::mem::replace(&mut self.recording.events[index], event),
                points,
            });
        }
        if let Some(mark) = self.undo_marks.last_mut() {
            mark.moved = Some(MoveUndo { strokes, pivots });
        }
        self.commands.push(moved.paste);
        if let Some(agent) = agent {
            self.agent_status = "Agent changed strokes. Undo takes it back.".into();
            let _ = agent.complete.send(Ok(agent.reply));
        }
    }

    pub(crate) fn undo_move(&mut self, undo: MoveUndo) {
        for old in undo.strokes {
            if let Some(event) = self.recording.events.get_mut(old.index) {
                *event = old.event;
            }
            let points = &mut self.move_tool.handles.points;
            match old.points {
                Some(old_points) => points.insert(old.index, old_points),
                None => points.remove(&old.index),
            };
            self.move_tool.mover.invalidate_from(old.index);
        }
        self.move_tool.handles.pivots = undo.pivots;
        self.select_strokes(self.move_tool.selected.clone());
    }

    /// Marks strokes as faintly as possible, so the paint stays visible: small dots for
    /// the points of the selected stroke or the handles around several, and a dashed line
    /// only for a path that a drag, a click or a button would change. Nothing shows while the pointer is elsewhere, unless
    /// the dots tell an attached agent's person what is selected.
    pub(crate) fn move_tool_overlay(
        &self,
        painter: &egui::Painter,
        canvas: Rect,
        projection: Option<CanvasProjection>,
        pointer: Option<Pos2>,
    ) {
        let tool = &self.move_tool;
        let shown = pointer.is_some()
            || tool.drag.is_some()
            || tool.lasso.is_some()
            || tool.pointing_at_button
            || self.agent_attachment.is_some();
        if !tool.on || !shown || tool.is_busy() || self.film_is_moving() {
            return;
        }
        let hovered = pointer
            .filter(|_| tool.drag.is_none() && tool.lasso.is_none())
            .and_then(|point| stroke_at(&self.recording, point));
        let size = Vec2::new(self.paint.dims.width as f32, self.paint.dims.height as f32);
        let on_screen = |point: Pos2| {
            let uv = (point.to_vec2() + self.plate_shift()) / size;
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

        if let Some(hit) = hovered.filter(|index| !tool.selected.contains(index)) {
            let mut part = stroke_parts::part_with(&self.recording, hit);
            if part.len() > MOST_HOVERED {
                part = vec![hit];
            }
            for (samples, _) in part.into_iter().filter_map(|index| self.path(index)) {
                draw(samples);
            }
        }
        if let Some(lasso) = &tool.lasso {
            let outline: Vec<_> = lasso.outline.iter().copied().map(on_screen).collect();
            for (width, color) in [(2., dark(60)), (1., light(130))] {
                let stroke = egui::Stroke::new(width, color);
                painter.extend(egui::Shape::dashed_line(&outline, stroke, 3., 4.));
            }
        }
        let on_pointer = pointer.map(on_screen);
        let dot = |point: Pos2, grabbed: Option<bool>| {
            let point = on_screen(point);
            let near = grabbed.unwrap_or_else(|| {
                self.agent_attachment.is_none()
                    && on_pointer.is_some_and(|at| at.distance(point) <= HANDLE_REACH)
            });
            let (radius, fill, ring) = if near {
                (4.5, light(220), dark(170))
            } else {
                (2., light(130), dark(90))
            };
            painter.circle(point, radius, fill, egui::Stroke::new(1., ring));
            point
        };
        if let [index] = tool.selected[..] {
            let Some((samples, _)) = self.path(index) else {
                return;
            };
            let places = self.points(index);
            let mut points = positions(samples, &places);
            let changed = tool.drag.map(|drag| match drag.grip {
                Grip::Point(point) => {
                    points[point] += drag.by();
                    bent(samples, &places, point, drag.by()).0
                }
                _ => {
                    points.iter_mut().for_each(|point| *point += drag.by());
                    let mut path = samples.to_vec();
                    drag.transform(drag.from).path(&mut path);
                    path
                }
            });
            if changed.is_some() || tool.pointing_at_button {
                draw(changed.as_deref().unwrap_or(samples));
            }
            for (number, point) in points.into_iter().enumerate() {
                dot(
                    point,
                    tool.drag.map(|drag| drag.grip == Grip::Point(number)),
                );
            }
            return;
        }

        let Some(frame) = self.frame() else {
            return;
        };
        let transform = tool.drag.map(|drag| drag.transform(frame.pivot));
        let moved = |point: Pos2| transform.map_or(point, |transform| transform.point(point));
        let changes = tool.drag.is_some_and(|drag| drag.grip != Grip::Pivot);
        for (number, index) in tool.selected.iter().enumerate() {
            let Some((samples, _)) = self.path(*index) else {
                continue;
            };
            if number < MOST_OUTLINES && (changes || tool.pointing_at_button) {
                let mut path = samples.to_vec();
                if let Some(transform) = &transform {
                    transform.path(&mut path);
                }
                draw(&path);
            }
            // The ends show which strokes are selected.
            for sample in [samples.first(), samples.last()].into_iter().flatten() {
                let end = on_screen(moved(Pos2::new(sample.x, sample.y)));
                painter.circle_filled(end, 1.7, dark(90));
                painter.circle_filled(end, 1.1, light(170));
            }
        }
        if self.agent_attachment.is_some() {
            return;
        }
        let holds = |grip| tool.drag.map(|drag| drag.grip == grip);
        let near = |point: Pos2| tool.drag.is_some_and(|drag| drag.from.distance(point) < 1.);
        for corner in frame.corners {
            dot(moved(corner), tool.drag.map(|_| near(corner)));
        }
        let turn = dot(moved(frame.turn), holds(Grip::Turn));
        painter.circle_stroke(turn, 7., egui::Stroke::new(1., dark(70)));
        painter.circle_stroke(turn, 6., egui::Stroke::new(1., light(110)));
        // The point that the strokes turn around.
        let by = tool.drag.filter(|drag| drag.grip == Grip::Pivot);
        let pivot = match by {
            Some(drag) => on_screen(frame.pivot + drag.by()),
            None => on_screen(moved(frame.pivot)),
        };
        let near = by.is_some()
            || (tool.drag.is_none()
                && on_pointer.is_some_and(|at| at.distance(pivot) <= HANDLE_REACH));
        let (arm, strength) = if near { (8., 230) } else { (5., 130) };
        for (width, color) in [(3., dark(strength / 2)), (1., light(strength))] {
            let stroke = egui::Stroke::new(width, color);
            for arm in [Vec2::new(arm, 0.), Vec2::new(0., arm)] {
                painter.line_segment([pivot - arm, pivot + arm], stroke);
            }
        }
    }

    /// The name of the selected strokes and a list of all parts.
    fn parts_ui(&mut self, ui: &mut egui::Ui) {
        let count = self.move_tool.selected.len();
        let can_edit = self.can_edit_stroke();
        let part = stroke_parts::name_of(&self.recording, &self.move_tool.selected);
        let part = part.map(str::to_owned);
        match count {
            0 => {}
            1 => drop(ui.strong("1 stroke selected")),
            _ => drop(ui.strong(format!("{count} strokes selected"))),
        }
        if count > 0 {
            ui.horizontal(|ui| {
                let field = egui::TextEdit::singleline(&mut self.move_tool.name)
                    .hint_text("Name, like tail")
                    .char_limit(40)
                    .desired_width(110.);
                let field = ui.add_enabled(can_edit, field);
                let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
                let name = self.move_tool.name.trim().to_owned();
                let new = can_edit && !name.is_empty() && part.as_deref() != Some(&name);
                let clicked = ui
                    .add_enabled(new, egui::Button::new("Make part"))
                    .on_hover_text("One click then selects all of these strokes together")
                    .clicked();
                if new && (clicked || (field.lost_focus() && enter)) {
                    self.name_part(Some(&name));
                }
            });
            if part.is_some()
                && ui
                    .add_enabled(can_edit, egui::Button::new("Split up part").small())
                    .on_hover_text("The strokes stay, but no longer belong together")
                    .clicked()
            {
                self.name_part(None);
            }
        }
        let parts: Vec<_> = stroke_parts::parts(&self.recording)
            .into_iter()
            .map(|(name, strokes)| (name.to_owned(), strokes))
            .collect();
        if parts.is_empty() {
            return;
        }
        ui.separator();
        let idle = self.move_tool.drag.is_none() && !self.move_tool.is_busy();
        egui::ScrollArea::vertical()
            .max_height(110.)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Parts");
                    for (name, strokes) in &parts {
                        let label = egui::SelectableLabel::new(part.as_ref() == Some(name), name);
                        let response = ui.add_enabled(idle, label);
                        if response
                            .on_hover_text(format!("Select its {strokes} strokes"))
                            .clicked()
                        {
                            let strokes = stroke_parts::strokes_of(&self.recording, name);
                            self.select_strokes(strokes);
                        }
                    }
                });
            });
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
        let window = egui::Window::new("Move Strokes")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(corner + Vec2::splat(12.))
            .show(ctx, |ui| {
                ui.set_width(230.);
                ui.label(
                    "Click a stroke, or draw a loop around several. Drag them to move them. One \
                     stroke bends at its points. Several scale at the corners and turn at the \
                     ring, around the cross, which you can drag.",
                );
                if let Some(progress) = progress {
                    ui.add(egui::ProgressBar::new(progress).text("Recalculating…"));
                }
                if !self.workbench_status.is_empty() {
                    ui.weak(&self.workbench_status);
                }
                self.parts_ui(ui);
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
