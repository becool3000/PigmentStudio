//! Glass plates in the window: the list in the workbench and the tool that slides a plate.

use crate::{
    gpu::{self, Surface},
    in_betweens,
    live_agent::PlateJob,
    move_tool::Handles,
    plates::{Easel, PerPlate, PlateChange, PlateRequest, BOARD},
    project,
    recording::{self, RecordedEvent},
    stroke::Source,
    stroke_move::{Moved, StrokeMover},
    workbench, Studio, UndoMark,
};
use egui::{Pos2, Vec2};
use serde_json::Value;
use std::collections::VecDeque;

const MOST_SLIDE_UNDOS: usize = 32;

/// What the window keeps for each drawing besides its paint.
#[derive(Default)]
pub struct WindowPlate {
    session: workbench::Session,
    session_history: VecDeque<workbench::Session>,
    undo_marks: Vec<UndoMark>,
    undo_depth: usize,
    handles: Handles,
}

impl PerPlate for WindowPlate {
    fn for_new_plate(&self) -> Self {
        Self {
            session: workbench::Session {
                jars: self.session.jars,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn for_copy(&self) -> Self {
        Self {
            session: self.session,
            handles: self.handles.clone(),
            ..Default::default()
        }
    }

    fn forget_undo(&mut self) {
        self.session_history.clear();
        self.undo_marks.clear();
        self.undo_depth = 0;
    }

    fn jars(&self) -> Vec<bool> {
        self.session.jars.to_vec()
    }

    fn open(jars: &[bool], state: &[u8]) -> Self {
        let mut plate = Self::default();
        for (jar, full) in plate.session.jars.iter_mut().zip(jars) {
            *jar = *full;
        }
        plate.session.loads = project::reservoir_loads(state);
        let (enabled, ready) = project::auto_flow_state(state);
        plate.session.auto_flow = enabled;
        plate.session.feed_ready = ready;
        plate
    }
}

/// Looking around is not a change.
fn changes_painting(request: &PlateRequest) -> bool {
    !matches!(
        request,
        PlateRequest::List | PlateRequest::Select { .. } | PlateRequest::SelectFrame { .. }
    )
}

impl in_betweens::Studio for Studio {
    fn run(&mut self, request: PlateRequest) -> Result<Value, String> {
        self.gravity.enabled = false;
        self.reset_pen();
        let changes = changes_painting(&request);
        let before = self.plates.drawing_id().to_owned();
        let mut plate = WindowPlate {
            session: self.workbench.session,
            session_history: std::mem::take(&mut self.workbench.history),
            undo_marks: std::mem::take(&mut self.undo_marks),
            undo_depth: self.gpu_undo_depth,
            handles: self.move_tool.take_handles(),
        };
        let result = self.plates.run(
            request,
            Easel {
                device: &self.device,
                queue: &self.queue,
                paint: &mut self.paint,
                recording: &mut self.recording,
                extra: &mut plate,
            },
        );
        self.workbench.session = plate.session;
        self.workbench.history = plate.session_history;
        self.undo_marks = plate.undo_marks;
        self.gpu_undo_depth = plate.undo_depth;
        if self.plates.drawing_id() != before {
            // The other drawing has its own strokes, palette and brushes.
            self.move_tool.reset();
            self.slide_tool.forget_undo();
            self.load_readback = None;
            self.rag_stain = None;
            self.reveal_jar = None;
            self.dry_notice_until = None;
            if self.plates.on_glass() {
                self.paint.layers.active = gpu::ActiveLayer::Paint;
            } else {
                self.slide_tool.on = false;
            }
        }
        self.move_tool.put_handles(plate.handles);
        if changes && result.is_ok() {
            self.document.changed();
        }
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
        self.commands.push(moved.paste);
        let strokes: Vec<_> = moved.changes.iter().map(|(index, _)| *index).collect();
        self.move_tool.forget_handles(&strokes);
        for (index, event) in moved.changes {
            self.recording.events[index] = event;
        }
    }

    fn way_back(&self, drawing: &str, frame: u32, plate: String) -> PlateRequest {
        self.plates.way_back(drawing, frame, plate)
    }
}

#[derive(Default)]
pub struct SlideTool {
    pub on: bool,
    /// The pointer device, the canvas point it grabbed and the offset at that time.
    drag: Option<(Source, Pos2, [i32; 2])>,
    /// Slide the plate with all its drawings, not only the one on the easel.
    all_frames: bool,
    /// Offsets of the drawing on the easel before each slide since its last brush stroke,
    /// and if the slide moved all drawings.
    undo: Vec<([i32; 2], bool)>,
    /// The plate that is getting a new name.
    renaming: Option<(String, String)>,
}

impl SlideTool {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Call when something newer can be undone.
    pub fn forget_undo(&mut self) {
        self.undo.clear();
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }
}

impl Studio {
    pub(crate) fn set_slide_tool(&mut self, on: bool) {
        self.end_stroke();
        self.slide_tool.on = on;
        self.slide_tool.drag = None;
        if on {
            self.leave_plate_tools();
            self.slide_tool.on = true;
            self.set_move_tool(false);
            self.note_tool = false;
            self.workbench.sampling = false;
        }
        self.window.request_redraw();
    }

    pub(crate) fn grab_plate(&mut self, source: Source, position: Pos2) {
        if self.plate_request.is_some() {
            return;
        }
        if let Some(point) = self.point_on(Surface::Canvas, position) {
            self.slide_tool.drag = Some((source, point, self.plates.offset()));
        }
    }

    /// Returns true when the pointer is sliding a plate.
    pub(crate) fn drag_plate(&mut self, source: Source, position: Pos2) -> bool {
        let Some((_, from, before)) = self.slide_tool.drag.filter(|drag| drag.0 == source) else {
            return false;
        };
        if let Some(point) = self.point_on(Surface::Canvas, position) {
            let by = point - from;
            let slid = [by.x, by.y].map(|by| by.round() as i32);
            let offset = [before[0] + slid[0], before[1] + slid[1]];
            self.plates.slide(offset, self.slide_tool.all_frames);
            self.window.request_redraw();
        }
        true
    }

    pub(crate) fn drop_plate(&mut self, source: Source) {
        if let Some((_, _, before)) = self.slide_tool.drag.filter(|drag| drag.0 == source) {
            self.slide_tool.drag = None;
            self.plate_slid_from(before);
        }
    }

    fn plate_slid_from(&mut self, before: [i32; 2]) {
        if self.plates.offset() == before {
            return;
        }
        if self.slide_tool.undo.len() == MOST_SLIDE_UNDOS {
            self.slide_tool.undo.remove(0);
        }
        let all = self.slide_tool.all_frames;
        self.slide_tool.undo.push((before, all));
        self.document.changed();
        self.window.request_redraw();
    }

    /// Takes back the last slide, if nothing newer can be undone.
    pub(crate) fn undo_slide(&mut self) -> bool {
        let Some((before, all)) = self.slide_tool.undo.pop() else {
            return false;
        };
        self.plates.slide(before, all);
        self.document.changed();
        self.window.request_redraw();
        true
    }

    /// Why the active tool can't touch the plate on the easel.
    pub(crate) fn plate_refuses_tool(&self) -> Option<&'static str> {
        if !self.plates.in_use() {
            return None;
        }
        let sketching = self.paint.layers.active == gpu::ActiveLayer::Sketch;
        if !self.plates.active_is_visible() {
            Some("This plate is hidden. Click its eye to show it.")
        } else if sketching && self.plates.on_glass() {
            Some("Charcoal belongs to the board. Select the board first.")
        } else if self.ink_selected && !sketching && self.plates.on_glass() {
            Some("Select the board for foreground ink. It stays fixed across frames.")
        } else {
            None
        }
    }

    /// Does the waiting plate request once the canvas is at rest. Call before a frame starts.
    pub(crate) fn run_plate_request(&mut self) {
        if self.plate_request.is_none()
            || !self.commands.is_empty()
            || !self.replay_queue.is_empty()
            || self.stroke.is_some()
            || self.restoring_undo
            || self.placement_pending
            || self.move_tool.is_busy()
            || self.slide_tool.is_dragging()
            || self.export_path.is_some()
            || self.film_is_busy()
        {
            return;
        }
        let Some((request, complete)) = self.plate_request.take() else {
            return;
        };
        if let PlateRequest::AddInBetweens(request) = request {
            self.start_in_betweens(&request, complete);
            return;
        }
        let changes = changes_painting(&request);
        let result = in_betweens::Studio::run(self, request);
        self.show_plates();
        match (complete, result) {
            (Some(complete), result) => {
                if result.is_ok() && changes {
                    self.agent_status = "Agent changed the glass plates.".into();
                }
                let _ = complete.send(result);
            }
            (None, Err(message)) => self.workbench_status = message,
            (None, Ok(_)) => self.workbench_status.clear(),
        }
        self.window.request_redraw();
    }

    pub(crate) fn run_plate_job(&mut self, job: PlateJob) {
        self.plate_request = Some((job.request, Some(job.complete)));
        self.window.request_redraw();
    }

    /// Brings the shown stack up to date outside of the frame.
    pub(crate) fn show_plates(&mut self) {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.refresh_plates(&mut encoder);
        self.queue.submit([encoder.finish()]);
    }

    /// Shows new paint in the stack. Call after the paint was encoded.
    pub(crate) fn refresh_plates(&mut self, encoder: &mut wgpu::CommandEncoder) {
        self.prepare_plates();
        let is_new = (self.plates).refresh(&self.device, &self.queue, encoder, &mut self.paint);
        if is_new || !self.plates.in_use() {
            if let Some(id) = self.stack_texture.take() {
                self.renderer.free_texture(&id);
            }
        }
        if is_new {
            let view = self.plates.shown(&mut self.paint).display_view();
            self.stack_texture = Some(self.renderer.register_native_texture(
                &self.device,
                &view,
                wgpu::FilterMode::Linear,
            ));
            self.window.request_redraw();
        }
        self.register_onion();
    }

    /// Why a recorded event can't go on the plate on the easel.
    pub(crate) fn check_plate_events(
        &self,
        events: &[recording::RecordedEvent],
    ) -> Result<(), String> {
        events
            .iter()
            .try_for_each(|event| self.plates.check_event(event))
    }

    pub(crate) fn plates_ui(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        let active = self.plates.infos().find(|plate| plate.active);
        let title = match active {
            Some(plate) if self.plates.in_use() => format!("Glass plates · {}", plate.name),
            _ => "Glass plates".into(),
        };
        egui::CollapsingHeader::new(title)
            .id_salt("glass_plates")
            .show(ui, |ui| {
                let idle =
                    self.plate_request.is_none() && self.stroke.is_none() && !self.film_is_busy();
                ui.add_enabled_ui(idle, |ui| self.plate_list(ui));
            });
    }

    fn plate_list(&mut self, ui: &mut egui::Ui) {
        if !self.plates.in_use() {
            ui.weak("Paint on clear sheets that lie over your painting and slide on their own.");
        }
        let mut request = None;
        let change = |plate: &str, change| PlateRequest::Change {
            plate: plate.into(),
            change,
        };
        let ids: Vec<String> = self.plates.infos().map(|plate| plate.id.into()).collect();
        let mut renaming = self.slide_tool.renaming.take();
        for (index, plate) in self.plates.infos().enumerate().rev() {
            ui.horizontal(|ui| {
                let eye = if plate.visible { "👁" } else { "—" };
                if ui
                    .small_button(eye)
                    .on_hover_text("Show or hide this plate")
                    .clicked()
                {
                    let visible = Some(!plate.visible);
                    request = Some(change(
                        plate.id,
                        PlateChange {
                            visible,
                            ..Default::default()
                        },
                    ));
                }
                let glass = plate.id != BOARD;
                match &mut renaming {
                    Some((id, name)) if id == plate.id => {
                        let edit = ui.add(egui::TextEdit::singleline(name).desired_width(90.));
                        edit.request_focus();
                        let done = ui.input(|input| input.key_pressed(egui::Key::Enter));
                        if done || edit.clicked_elsewhere() {
                            let name = Some(name.clone());
                            request = Some(change(
                                plate.id,
                                PlateChange {
                                    name,
                                    ..Default::default()
                                },
                            ));
                            renaming = None;
                        }
                    }
                    _ => {
                        let label = ui
                            .selectable_label(plate.active, plate.name)
                            .on_hover_text("Click to paint on this plate. Double-click to rename.");
                        if label.double_clicked() {
                            renaming = Some((plate.id.into(), plate.name.into()));
                        } else if label.clicked() && !plate.active {
                            request = Some(PlateRequest::Select {
                                plate: plate.id.into(),
                            });
                        }
                    }
                }
                if !glass {
                    return;
                }
                let end = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(end, |ui| {
                    if ui
                        .small_button("🗑")
                        .on_hover_text("Delete this plate")
                        .clicked()
                    {
                        request = Some(PlateRequest::Delete {
                            plate: plate.id.into(),
                        });
                    }
                    for (icon, help, above) in [
                        ("⬇", "Move back", index.checked_sub(2)),
                        ("⬆", "Move to the front", Some(index + 1)),
                    ] {
                        let above = above.and_then(|above| ids.get(above));
                        if ui
                            .add_enabled(above.is_some(), egui::Button::new(icon).small())
                            .on_hover_text(help)
                            .clicked()
                        {
                            request = Some(change(
                                plate.id,
                                PlateChange {
                                    above: above.cloned(),
                                    ..Default::default()
                                },
                            ));
                        }
                    }
                });
            });
        }
        self.slide_tool.renaming = renaming;

        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Add plate")
                .on_hover_text(
                    "Lay clear glass over the active plate. It starts with clean brushes and a \
                     copy of your palette.",
                )
                .clicked()
            {
                request = Some(PlateRequest::Add {
                    name: None,
                    above: None,
                });
            }
            if self.plates.can_restore()
                && ui
                    .button("Bring back")
                    .on_hover_text("Bring back what you deleted last")
                    .clicked()
            {
                request = Some(PlateRequest::Restore);
            }
        });
        if self.plates.on_glass() {
            let before = self.plates.offset();
            let mut offset = before;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(self.slide_tool.on, "Slide plate")
                    .on_hover_text("Drag on the canvas to slide what this plate shows")
                    .clicked()
                {
                    self.set_slide_tool(!self.slide_tool.on);
                }
                for (value, name) in offset.iter_mut().zip(["x ", "y "]) {
                    ui.add(egui::DragValue::new(value).prefix(name));
                }
                if before != [0, 0] && ui.small_button("Put back").clicked() {
                    offset = [0, 0];
                }
                if self.plates.position().1 > 1 {
                    ui.checkbox(&mut self.slide_tool.all_frames, "All frames")
                        .on_hover_text("Slide all drawings of this plate, not only this one");
                }
            });
            if offset != before {
                self.plates.slide(offset, self.slide_tool.all_frames);
                self.plate_slid_from(before);
            }
        }
        if self.plates.in_use() {
            let here = self.plates.infos().find(|plate| plate.active);
            let (id, mut distance) = here.map_or((BOARD.into(), 1.), |plate| {
                (plate.id.to_owned(), plate.distance)
            });
            let nearest = if self.plates.on_glass() { 0.2 } else { 1. };
            let field = egui::DragValue::new(&mut distance)
                .range(nearest..=100.)
                .speed(0.02)
                .max_decimals(1)
                .prefix("Distance ");
            if ui
                .add(field)
                .on_hover_text(
                    "How far away this plate is when the camera moves. 1 follows the camera. \
                     Larger ones move less, like mountains. Smaller ones rush past, like snow \
                     in front.",
                )
                .changed()
            {
                let distance = Some(distance);
                request = Some(change(
                    &id,
                    PlateChange {
                        distance,
                        ..Default::default()
                    },
                ));
            }
        }
        if let Some(request) = request {
            self.end_stroke();
            self.plate_request = Some((request, None));
            self.window.request_redraw();
        }
    }

    /// Where the plate on the easel lies on the canvas.
    pub(crate) fn plate_shift(&self) -> Vec2 {
        let [x, y] = self.plates.offset();
        Vec2::new(x as f32, y as f32)
    }
}
