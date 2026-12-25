//! The camera in the window: dragging and zooming what the film shows.

use crate::{
    camera::{Camera, Key, KeyRequest, ZOOM},
    gpu::Surface,
    in_betweens::Ease,
    plates::PlateRequest,
    stroke::Source,
    Studio,
};
use egui::Pos2;
use std::time::{Duration, Instant};

const MOST_UNDOS: usize = 64;
/// Changes of the same key in quick succession are undone together.
const PAUSE: Duration = Duration::from_millis(700);

#[derive(Default)]
pub(super) struct CameraPanel {
    /// The canvas shows what the camera sees, and dragging moves the camera.
    pub on: bool,
    /// The pointer device, the canvas point it grabbed and the camera at that time.
    drag: Option<(Source, Pos2, Key)>,
    undo: Vec<Camera>,
    /// The frame of the latest change and its time.
    latest: Option<(u32, Instant)>,
}

impl Studio {
    pub(crate) fn camera_is_on(&self) -> bool {
        self.film.camera.on
    }

    /// Painting, sliding and moving strokes need the plates as they were painted.
    pub(crate) fn leave_plate_tools(&mut self) {
        self.slide_tool.on = false;
        self.film.camera.on = false;
    }

    fn set_camera_tool(&mut self, on: bool) {
        self.end_stroke();
        self.stop_film();
        if on {
            self.set_slide_tool(false);
            self.set_move_tool(false);
            self.note_tool = false;
            self.workbench.sampling = false;
        }
        self.film.camera.on = on;
        self.film.camera.drag = None;
        self.window.request_redraw();
    }

    /// The camera at the frame on the easel, with or without a key there.
    fn camera_now(&self) -> Key {
        let frame = self.plates.frame();
        let dims = self.paint.dims;
        self.plates.camera().at(frame).unwrap_or(Key {
            frame: frame + 1,
            x: dims.width as f32 / 2.,
            y: dims.height as f32 / 2.,
            zoom: 1.,
            shake: 0.,
            ease: Ease::default(),
        })
    }

    fn put_camera(&mut self, keys: Vec<Key>) {
        let requests: Vec<KeyRequest> = keys.into_iter().map(Into::into).collect();
        match Camera::new(requests, self.paint.dims) {
            Ok(camera) if camera != *self.plates.camera() => {
                self.plates.put_camera(camera);
                self.document.changed();
            }
            Ok(_) => {}
            Err(message) => self.workbench_status = message,
        }
        self.window.request_redraw();
    }

    fn remember_camera(&mut self, frame: u32) {
        let now = Instant::now();
        let panel = &mut self.film.camera;
        let latest = panel.latest.replace((frame, now));
        if latest.is_some_and(|(last, time)| last == frame && now - time < PAUSE) {
            return;
        }
        if panel.undo.len() == MOST_UNDOS {
            panel.undo.remove(0);
        }
        panel.undo.push(self.plates.camera().clone());
    }

    /// Sets the key at its frame, kept inside of the painting.
    fn change_camera(&mut self, key: Key) {
        self.remember_camera(key.frame);
        let mut key = key;
        key.zoom = key.zoom.clamp(*ZOOM.start(), *ZOOM.end());
        let dims = self.paint.dims;
        for (at, size) in [(&mut key.x, dims.width), (&mut key.y, dims.height)] {
            let half = size as f32 / 2.;
            let room = half * (1. - 1. / key.zoom);
            *at = at.clamp(half - room, half + room);
        }
        let mut keys = self.plates.camera().keys().to_vec();
        keys.retain(|other| other.frame != key.frame);
        keys.push(key);
        self.put_camera(keys);
    }

    pub(crate) fn grab_camera(&mut self, source: Source, position: Pos2) {
        if !self.can_change_frames() {
            return;
        }
        if let Some(point) = self.point_on(Surface::Canvas, position) {
            let key = self.camera_now();
            self.workbench_status = if key.zoom > 1. {
                String::new()
            } else {
                "Zoom in first with the wheel. Then the camera has room to move.".into()
            };
            self.film.camera.drag = Some((source, point, key));
        }
    }

    /// Returns true when the pointer is moving the camera.
    pub(crate) fn drag_camera(&mut self, source: Source, position: Pos2) -> bool {
        let Some((_, from, key)) = self.film.camera.drag.filter(|drag| drag.0 == source) else {
            return false;
        };
        let point = self.point_on(Surface::Canvas, position);
        if let Some(point) = point.filter(|point| key.zoom > 1. && *point != from) {
            // What is below the pointer follows it.
            let by = (point - from) / key.zoom;
            self.change_camera(Key {
                x: key.x - by.x,
                y: key.y - by.y,
                ..key
            });
        }
        true
    }

    pub(crate) fn drop_camera(&mut self, source: Source) {
        if self.film.camera.drag.is_some_and(|drag| drag.0 == source) {
            self.film.camera.drag = None;
            self.film.camera.latest = None;
        }
    }

    /// Returns true when the wheel zoomed the camera and not the view of the canvas.
    pub(crate) fn zoom_camera(&mut self, cursor: Pos2, steps: f32) -> bool {
        if !self.film.camera.on || self.point_on(Surface::Canvas, cursor).is_none() {
            return false;
        }
        if self.can_change_frames() && !self.film_is_moving() {
            let key = self.camera_now();
            let zoom = key.zoom * 1.03f32.powf(steps);
            self.change_camera(Key { zoom, ..key });
        }
        true
    }

    pub(crate) fn can_undo_camera(&self) -> bool {
        self.film.camera.on && !self.film.camera.undo.is_empty()
    }

    pub(crate) fn undo_camera(&mut self) -> bool {
        if !self.can_undo_camera() {
            return false;
        }
        if let Some(before) = self.film.camera.undo.pop() {
            self.film.camera.latest = None;
            self.put_camera(before.keys().to_vec());
        }
        true
    }

    pub(super) fn camera_button(&mut self, ui: &mut egui::Ui, can_change: bool) {
        let on = self.film.camera.on;
        let button = egui::Button::new("🎥").selected(on);
        if ui
            .add_enabled(on || can_change, button)
            .on_hover_text(
                "Camera: drag the picture to move the camera, and turn the wheel to zoom. Each \
                 change is kept at this frame. In the list of glass plates you can say how far \
                 away each one is.",
            )
            .clicked()
        {
            self.set_camera_tool(!on);
        }
    }

    /// Takes the place of the drawing buttons while the camera is on.
    pub(super) fn camera_controls(&mut self, ui: &mut egui::Ui) -> Option<PlateRequest> {
        let before = self.camera_now();
        let mut key = before;
        let zoom = egui::DragValue::new(&mut key.zoom)
            .range(ZOOM)
            .speed(0.005)
            .fixed_decimals(2);
        ui.add(zoom.prefix("Zoom "))
            .on_hover_text("How close the camera is at this frame");
        let shake = egui::DragValue::new(&mut key.shake)
            .range(0. ..=60.)
            .speed(0.1)
            .fixed_decimals(0);
        ui.add(shake.prefix("Shake "))
            .on_hover_text("How many pixels the picture jumps at most, as in strong wind");
        egui::ComboBox::from_id_salt("camera_ease")
            .width(84.)
            .selected_text(name(key.ease))
            .show_ui(ui, |ui| {
                for ease in [Ease::Both, Ease::SpeedUp, Ease::SlowDown, Ease::Even] {
                    ui.selectable_value(&mut key.ease, ease, name(ease));
                }
            })
            .response
            .on_hover_text("How the camera moves from the key before to this one");
        if key != before {
            self.change_camera(key);
        }

        let keys = self.plates.camera().keys().to_vec();
        let here = keys.iter().any(|key| key.frame == before.frame);
        let mut request = None;
        if ui
            .button("+ Key")
            .on_hover_text("Go one second on from the last key and keep the camera there")
            .clicked()
        {
            self.film.camera.latest = None;
            if keys.is_empty() {
                self.change_camera(before);
            }
            let last = self.plates.camera().keys().last().copied();
            let last = last.unwrap_or(before);
            let frame = last.frame + self.plates.fps();
            self.change_camera(Key { frame, ..last });
            request = Some(PlateRequest::SelectFrame { frame, plate: None });
        }
        if ui
            .add_enabled(here, egui::Button::new("🗑").small())
            .on_hover_text("Delete the camera key at this frame")
            .clicked()
        {
            self.film.camera.latest = None;
            self.remember_camera(before.frame);
            let others = keys.into_iter().filter(|key| key.frame != before.frame);
            self.put_camera(others.collect());
        }
        request
    }
}

fn name(ease: Ease) -> &'static str {
    match ease {
        Ease::Both => "Soft",
        Ease::SpeedUp => "Speed up",
        Ease::SlowDown => "Slow down",
        Ease::Even => "Even",
    }
}
