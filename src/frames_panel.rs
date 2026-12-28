//! The frames of the glass plates in the window: the strip below the canvas and playback.

mod between;
mod camera;

use crate::{
    camera::Key,
    document::SaveStamp,
    film_export::{Filming, Kind, Plan, Request},
    live_agent::{FilmJob, PlateReply},
    plates::{DrawingChange, PlateRequest, FASTEST},
    studio_style, Studio,
};
use between::BetweenPanel;
use camera::CameraPanel;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind};
use std::time::{Duration, Instant};

const ROW: f32 = 18.;
const MOST_ROWS: usize = 5;
const NAMES: f32 = 76.;

#[derive(Default)]
pub struct FilmPanel {
    /// When the next frame shows. `None` while the film stands still.
    pub next: Option<Instant>,
    /// The pointer drags along the strip to look at frames.
    scrubbing: bool,
    /// The neighbor drawings show as faint tracings while the film stands still.
    onion: bool,
    onion_texture: Option<(wgpu::Texture, egui::TextureId)>,
    pub show_export: bool,
    export: ExportChoice,
    /// The film that is being written.
    job: Option<ExportJob>,
    between: BetweenPanel,
    camera: CameraPanel,
}

struct ExportChoice {
    kind: Kind,
    max_edge: Option<u32>,
    repeat: u32,
}

impl Default for ExportChoice {
    fn default() -> Self {
        Self {
            kind: Kind::Gif,
            max_edge: Some(640),
            repeat: 1,
        }
    }
}

struct ExportJob {
    filming: Filming,
    /// The painting has to stay like this until the end.
    painting: SaveStamp,
    agent: Option<PlateReply>,
}

impl FilmPanel {
    pub fn stand_still(&mut self) {
        self.next = None;
        self.scrubbing = false;
    }

    /// For another painting.
    pub fn start_over(&mut self) {
        self.stand_still();
        self.camera = Default::default();
    }
}

impl Studio {
    /// Another frame than the one on the easel shows.
    pub(crate) fn film_is_moving(&self) -> bool {
        self.film.next.is_some() || self.film.scrubbing || self.film_is_busy()
    }

    /// A film is being written, or in-betweens are being painted.
    pub(crate) fn film_is_busy(&self) -> bool {
        self.film.job.is_some() || self.film.between.is_busy()
    }

    /// Returns to the frame on the easel.
    pub(crate) fn stop_film(&mut self) {
        if self.film_is_moving() && !self.film_is_busy() {
            self.film.stand_still();
            self.plates.peek(None);
            self.window.request_redraw();
        }
    }

    /// Chooses what the plates show. Call before they are drawn.
    pub(crate) fn prepare_plates(&mut self) {
        let on = self.film.onion && !self.film_is_moving();
        self.plates.show_onion(on);
        // The film shows what the camera sees. Painting needs the plates as they are.
        let film = self.film.next.is_some() || self.film.job.is_some();
        self.plates.look_through(film || self.film.camera.on);
    }

    /// Lets the window show the tracing. Call after the plates were drawn.
    pub(crate) fn register_onion(&mut self) {
        let new = self.plates.onion_skin();
        let known = self.film.onion_texture.as_ref();
        if new.is_none() || new == known.map(|(texture, _)| texture) {
            return;
        }
        let new = new.cloned();
        if let Some((_, id)) = self.film.onion_texture.take() {
            self.renderer.free_texture(&id);
        }
        self.film.onion_texture = new.map(|texture| {
            let view = texture.create_view(&Default::default());
            let filter = wgpu::FilterMode::Linear;
            let id = (self.renderer).register_native_texture(&self.device, &view, filter);
            (texture, id)
        });
        self.window.request_redraw();
    }

    /// The tracing to lay over the canvas now.
    pub(crate) fn onion_texture(&self) -> Option<egui::TextureId> {
        let shown = self.film.onion && !self.film_is_moving();
        let texture = self.plates.onion_skin().filter(|_| shown)?;
        let (known, id) = self.film.onion_texture.as_ref()?;
        (known == texture).then_some(*id)
    }

    /// Starts to write the film. The answer goes to the agent, or else to the status line.
    fn start_filming(&mut self, request: Request, agent: Option<PlateReply>) {
        self.end_stroke();
        self.stop_film();
        let (fps, frames) = (self.plates.fps(), self.plates.frames());
        match Plan::new(request, self.paint.dims, fps, frames) {
            Ok(plan) => {
                self.film.job = Some(ExportJob {
                    filming: Filming::start(plan),
                    painting: self.document.stamp(self.document_appearance()),
                    agent,
                });
            }
            Err(message) => self.film_is_done(Err(message), agent),
        }
        self.window.request_redraw();
    }

    pub(crate) fn run_film_job(&mut self, job: FilmJob) {
        self.start_filming(job.request, Some(job.complete));
    }

    fn film_is_done(
        &mut self,
        result: Result<serde_json::Value, String>,
        agent: Option<PlateReply>,
    ) {
        self.status = match &result {
            Ok(film) => format!("Saved {}", film["out"].as_str().unwrap_or("the film")),
            Err(message) => format!("The film was not saved. {message}"),
        };
        if let Some(agent) = agent {
            let _ = agent.send(result);
        }
        self.window.request_redraw();
    }

    /// Draws the next picture for the film that is being written.
    pub(crate) fn step_filming(&mut self) {
        let Some(mut job) = self.film.job.take() else {
            return;
        };
        let _ = self.device.poll(wgpu::Maintain::Poll);
        let result = if job.painting == self.document.stamp(self.document_appearance()) {
            let (device, queue) = (&self.device, &self.queue);
            (job.filming).step(&mut self.plates, device, queue, &mut self.paint)
        } else {
            Some(Err("The painting changed in the meantime.".into()))
        };
        self.window.request_redraw();
        if let Some(result) = result {
            self.plates.peek(None);
            self.film_is_done(result, job.agent);
        } else {
            let (drawn, total) = job.filming.progress();
            self.status = format!("Saving the film: frame {drawn} of {total}");
            self.film.job = Some(job);
        }
    }

    pub(crate) fn film_export_ui(&mut self, ctx: &egui::Context) {
        if !self.film.show_export {
            return;
        }
        let (fps, frames) = (self.plates.fps(), self.plates.frames());
        let longest = self.paint.dims.width.max(self.paint.dims.height);
        let mut open = frames > 1;
        let mut save = false;
        let choice = &mut self.film.export;
        egui::Window::new("Save film")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (kind, name) in [
                        (Kind::Gif, "GIF"),
                        (Kind::Video, "Video (MP4)"),
                        (Kind::Images, "Images (PNG)"),
                    ] {
                        ui.selectable_value(&mut choice.kind, kind, name);
                    }
                });
                ui.weak(match choice.kind {
                    Kind::Gif => "Repeats forever. It has at most 255 colors.",
                    Kind::Video => "The best colors in one small file.",
                    Kind::Images => "One numbered picture for every frame, for video editors.",
                });
                ui.horizontal(|ui| {
                    ui.label("Longest edge");
                    for size in [480, 640, 1080].into_iter().filter(|size| *size < longest) {
                        ui.selectable_value(&mut choice.max_edge, Some(size), format!("{size} px"));
                    }
                    let full = choice.max_edge.is_none_or(|size| size >= longest);
                    if ui
                        .selectable_label(full, format!("Full ({longest} px)"))
                        .clicked()
                    {
                        choice.max_edge = None;
                    }
                });
                let mut repeat = 1;
                if choice.kind == Kind::Video {
                    ui.horizontal(|ui| {
                        ui.label("Play it");
                        let times = egui::DragValue::new(&mut choice.repeat).range(1..=100);
                        ui.add(times.speed(0.05).suffix(" times"));
                    });
                    repeat = choice.repeat;
                }
                let seconds = f64::from(frames * repeat) / f64::from(fps);
                ui.label(format!("{} frames, {seconds:.1} seconds", frames * repeat));
                save = ui.button("Save…").clicked();
            });
        self.film.show_export = open;
        if save {
            self.save_film_dialog();
        }
    }

    fn save_film_dialog(&mut self) {
        self.end_stroke();
        let ExportChoice {
            kind,
            max_edge,
            repeat,
        } = self.film.export;
        let dialog = rfd::FileDialog::new().set_parent(&*self.window);
        let file = |dialog: rfd::FileDialog, name, end| {
            let dialog = dialog.add_filter(name, &[end]);
            let named = dialog.set_file_name(self.export_name(&format!(".{end}")));
            named.save_file().map(|path| path.with_extension(end))
        };
        let out = match kind {
            Kind::Gif => file(dialog, "Animated GIF", "gif"),
            Kind::Video => file(dialog, "Video", "mp4"),
            Kind::Images => dialog.pick_folder().map(|folder| {
                // A new folder every time, so old frames never mix with new ones.
                let name = format!("{} frames", self.export_stem().replace('.', "-"));
                let numbered = (2..).map(|number| folder.join(format!("{name} {number}")));
                let mut names = std::iter::once(folder.join(&name)).chain(numbered);
                names.find(|path| !path.exists()).unwrap_or(folder)
            }),
        };
        if let Some(out) = out {
            self.film.show_export = false;
            let repeat = (kind == Kind::Video).then_some(repeat);
            let request = Request {
                effects: Default::default(),
                out,
                repeat,
                max_edge,
            };
            self.start_filming(request, None);
        }
    }

    fn play_film(&mut self) {
        self.end_stroke();
        self.film.next = Some(Instant::now() + self.frame_time());
        self.plates.peek(Some(self.plates.frame()));
        self.window.request_redraw();
    }

    fn frame_time(&self) -> Duration {
        Duration::from_secs(1) / self.plates.fps()
    }

    /// Shows the frame that is due. Frames are left out when showing them takes too long.
    pub(crate) fn advance_film(&mut self, now: Instant) {
        let Some(next) = self.film.next.filter(|next| *next <= now) else {
            return;
        };
        let time = self.frame_time();
        let late = (now - next).as_nanos() / time.as_nanos();
        let late = u32::try_from(late).unwrap_or(u32::MAX);
        // After a long pause the rhythm starts over.
        let from = if late > 8 { now } else { next + time * late };
        self.film.next = Some(from + time);
        let frames = u64::from(self.plates.frames());
        let frame = (u64::from(self.plates.shown_frame()) + u64::from(late) + 1) % frames;
        self.plates.peek(Some(frame as u32));
        self.window.request_redraw();
    }

    /// The strip below the canvas. Only paintings with glass plates have one.
    pub(crate) fn frames_ui(&mut self, ctx: &egui::Context) {
        if self.plates.strips().len() == 0 && self.plates.camera().is_empty() {
            return;
        }
        egui::TopBottomPanel::bottom("frames")
            .frame(
                egui::Frame::new()
                    .fill(studio_style::PANEL)
                    .stroke(Stroke::new(1., studio_style::TRIM))
                    .inner_margin(egui::Margin::symmetric(8, 5)),
            )
            .show(ctx, |ui| {
                let request = ui
                    .horizontal_wrapped(|ui| self.frame_buttons(ui))
                    .inner
                    .or(self.frame_strips(ui));
                if let Some(request) = request {
                    if !matches!(request, PlateRequest::SetSpeed { .. }) {
                        self.end_stroke();
                        self.stop_film();
                    }
                    self.plate_request = Some((request, None));
                    self.window.request_redraw();
                }
            });
    }

    fn can_change_frames(&self) -> bool {
        self.plate_request.is_none()
            && self.stroke.is_none()
            && self.agent_attachment.is_none()
            && !self.film_is_busy()
    }

    fn frame_buttons(&mut self, ui: &mut egui::Ui) -> Option<PlateRequest> {
        let mut request = None;
        let (frame, frames) = (self.plates.frame(), self.plates.frames());
        let typing = ui.ctx().wants_keyboard_input();
        let can_change = self.can_change_frames();
        let mut step = |ui: &mut egui::Ui, icon: &str, help: &str, key, to: u32| {
            let enabled = can_change && frames > 1;
            let pressed = enabled
                && !typing
                && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
            let button = ui.add_enabled(enabled, egui::Button::new(icon));
            if button.on_hover_text(help).clicked() || pressed {
                let frame = to + 1;
                request = Some(PlateRequest::SelectFrame { frame, plate: None });
            }
        };
        let last = (frame + frames - 1) % frames;
        step(ui, "⏴", "Previous frame (,)", egui::Key::Comma, last);
        let next = (frame + 1) % frames;
        step(ui, "⏵", "Next frame (.)", egui::Key::Period, next);

        let playing = self.film.next.is_some();
        let play = egui::Button::new(if playing { "⏹ Stop" } else { "▶ Play" });
        if ui
            .add_enabled(playing || frames > 1 && !self.film_is_busy(), play)
            .on_disabled_hover_text("Add a frame first")
            .clicked()
        {
            if playing {
                self.stop_film();
            } else {
                self.play_film();
            }
        }
        ui.label(format!("{} of {frames}", self.plates.shown_frame() + 1));
        let onion = egui::Button::new("Onion").selected(self.film.onion);
        if ui
            .add_enabled(self.film.onion || self.plates.position().1 > 1, onion)
            .on_hover_text(
                "Onion skin: trace the drawing before this one in red and the next one in blue",
            )
            .on_disabled_hover_text("Select a glass plate with at least two drawings")
            .clicked()
        {
            self.film.onion = !self.film.onion;
        }
        self.camera_button(ui, can_change);
        ui.add_enabled_ui(can_change, |ui| {
            let mut fps = self.plates.fps();
            let speed = egui::DragValue::new(&mut fps)
                .range(1..=FASTEST)
                .speed(0.1)
                .suffix(" fps");
            if ui.add(speed).on_hover_text("Frames in a second").changed() {
                request = Some(PlateRequest::SetSpeed { fps });
            }
            ui.separator();
            if self.camera_is_on() {
                request = self.camera_controls(ui).or(request.take());
                return;
            }
            ui.add_enabled_ui(self.plates.on_glass(), |ui| {
                request = self.drawing_buttons(ui).or(request.take());
                self.in_betweens_button(ui);
            })
            .response
            .on_disabled_hover_text(
                "The board stays the same in the whole film. Select a glass plate to give it \
                 frames.",
            );
        });
        request
    }

    fn drawing_buttons(&self, ui: &mut egui::Ui) -> Option<PlateRequest> {
        let mut request = None;
        let id = || self.plates.drawing_id().to_owned();
        let change = |change| {
            Some(PlateRequest::ChangeDrawing {
                drawing: id(),
                change,
            })
        };
        let (position, count) = self.plates.position();
        for (name, help, copy_of) in [
            (
                "+ Copy",
                "Add a copy after this frame, to change it a little",
                Some(id()),
            ),
            (
                "+ Empty",
                "Add an empty frame after this one, with your palette",
                None,
            ),
        ] {
            if ui.button(name).on_hover_text(help).clicked() {
                request = Some(PlateRequest::AddDrawing {
                    plate: None,
                    copy_of,
                    position: None,
                    hold: None,
                });
            }
        }
        let mut hold = self.plates.hold();
        let field = egui::DragValue::new(&mut hold)
            .range(1..=600)
            .speed(0.05)
            .prefix("Hold ");
        if ui
            .add(field)
            .on_hover_text("For how many frames this drawing stays")
            .changed()
        {
            request = change(DrawingChange {
                hold: Some(hold),
                ..Default::default()
            });
        }
        for (icon, help, to) in [
            ("⬅", "Move this drawing earlier", position - 1),
            ("➡", "Move this drawing later", position + 1),
        ] {
            let button = egui::Button::new(icon).small();
            if ui
                .add_enabled((1..=count).contains(&to), button)
                .on_hover_text(help)
                .clicked()
            {
                request = change(DrawingChange {
                    position: Some(to),
                    ..Default::default()
                });
            }
        }
        let delete = egui::Button::new("🗑").small();
        if ui
            .add_enabled(count > 1, delete)
            .on_hover_text("Delete this drawing")
            .clicked()
        {
            request = Some(PlateRequest::DeleteDrawing { drawing: id() });
        }
        if self.plates.can_restore()
            && ui
                .add(egui::Button::new("⟲").small())
                .on_hover_text("Bring back what you deleted last")
                .clicked()
        {
            request = Some(PlateRequest::Restore);
        }
        request
    }

    /// One row of drawings for each plate. Repeats are faint.
    fn frame_strips(&mut self, ui: &mut egui::Ui) -> Option<PlateRequest> {
        let frames = self.plates.frames();
        if frames == 1 {
            return None;
        }
        let shown = self.plates.shown_frame();
        let on_easel = self.plates.drawing_id();
        let can_change = self.can_change_frames();
        let playing = self.film.next.is_some();
        let room = ui.available_width() - NAMES - 8.;
        let width = (room / frames as f32).clamp(9., 26.);
        let mut dragged = None;
        let mut picked = None;
        let camera = self.camera_is_on() || !self.plates.camera().is_empty();
        let rows = self.plates.strips().len() + usize::from(camera);
        let height = ROW * rows.min(MOST_ROWS) as f32;
        egui::ScrollArea::both()
            .max_height(height + 10.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                if camera {
                    let row = Row {
                        frames,
                        width,
                        shown,
                        still: playing || self.film_is_busy(),
                    };
                    let keys = self.plates.camera().keys();
                    match row.camera(ui, keys, self.camera_is_on()) {
                        Some(Pointed::At(frame)) => dragged = Some(frame),
                        Some(Pointed::Picked(frame)) => picked = Some((frame, None)),
                        None => {}
                    }
                }
                for strip in self.plates.strips().rev() {
                    let size = vec2(NAMES + width * frames as f32, ROW - 1.);
                    let (area, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
                    let start = area.left() + NAMES;
                    let frame_at = |x: f32| ((x - start) / width).clamp(0., frames as f32 - 1.);
                    let pointer = response.interact_pointer_pos();
                    if let Some(at) = pointer.map(|pointer| frame_at(pointer.x) as u32) {
                        if response.dragged() && !playing && !self.film_is_busy() {
                            dragged = Some(at);
                        }
                        if response.clicked() || response.drag_stopped() {
                            picked = Some((at, Some(strip.plate.to_owned())));
                        }
                    }
                    if !ui.is_rect_visible(area) {
                        continue;
                    }
                    let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
                    let ink = |strength: f32| ui.visuals().text_color().gamma_multiply(strength);
                    let names = painter.with_clip_rect(Rect::from_min_max(
                        area.min,
                        pos2(start - 4., area.bottom()),
                    ));
                    names.text(
                        area.left_center(),
                        Align2::LEFT_CENTER,
                        strip.name,
                        FontId::proportional(12.),
                        ink(if strip.active { 1. } else { 0.6 }),
                    );
                    let length: u32 = strip.drawings.iter().map(|(_, hold)| hold).sum();
                    let mut from = 0;
                    for (index, (id, hold)) in strip.drawings.iter().enumerate().cycle() {
                        if from >= frames {
                            break;
                        }
                        let to = (from + hold).min(frames);
                        let cell = Rect::from_min_max(
                            pos2(start + from as f32 * width, area.top()),
                            pos2(start + to as f32 * width - 1., area.bottom()),
                        );
                        let repeats = from >= length;
                        let fill = if *id == on_easel && !repeats {
                            studio_style::BRONZE.gamma_multiply(0.55)
                        } else if repeats {
                            Color32::TRANSPARENT
                        } else {
                            ink(0.13)
                        };
                        painter.rect_filled(cell, CornerRadius::same(2), fill);
                        if repeats {
                            painter.rect_stroke(
                                cell,
                                CornerRadius::same(2),
                                Stroke::new(1., ink(0.12)),
                                StrokeKind::Inside,
                            );
                        }
                        if width * *hold as f32 >= 15. || index < 9 {
                            painter.text(
                                cell.left_center() + vec2(3., 0.),
                                Align2::LEFT_CENTER,
                                index + 1,
                                FontId::proportional(10.),
                                ink(if repeats { 0.25 } else { 0.75 }),
                            );
                        }
                        from = to;
                    }
                    let head = start + (shown as f32 + 0.5) * width;
                    painter.vline(head, area.y_range(), Stroke::new(1.5, studio_style::TEAL));
                }
            });
        if let Some((frame, plate)) = picked {
            self.stop_film();
            let frame = frame + 1;
            return can_change.then_some(PlateRequest::SelectFrame { frame, plate });
        }
        if let Some(frame) = dragged {
            self.film.scrubbing = true;
            self.plates.peek(Some(frame));
            self.window.request_redraw();
        }
        None
    }
}

/// What the pointer does on a row of the strip, with a frame counted from 0.
enum Pointed {
    At(u32),
    Picked(u32),
}

struct Row {
    frames: u32,
    /// Points for each frame.
    width: f32,
    shown: u32,
    still: bool,
}

impl Row {
    /// The keys of the camera as marks on a line.
    fn camera(&self, ui: &mut egui::Ui, keys: &[Key], on: bool) -> Option<Pointed> {
        let size = vec2(NAMES + self.width * self.frames as f32, ROW - 1.);
        let (area, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let start = area.left() + NAMES;
        let middle = |frame: u32| start + (frame as f32 + 0.5) * self.width;
        let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        let ink = |strength: f32| ui.visuals().text_color().gamma_multiply(strength);
        painter.text(
            area.left_center(),
            Align2::LEFT_CENTER,
            "Camera",
            FontId::proportional(12.),
            ink(if on { 1. } else { 0.6 }),
        );
        let y = area.center().y;
        if let Some((first, last)) = keys.first().zip(keys.last()) {
            let line = middle(first.frame - 1)..=middle(last.frame - 1);
            painter.hline(line, y, Stroke::new(1., ink(0.35)));
        }
        for key in keys {
            let mark = Rect::from_center_size(pos2(middle(key.frame - 1), y), vec2(6., 6.));
            let here = on && key.frame == self.shown + 1;
            let fill = if here { studio_style::BRONZE } else { ink(0.7) };
            painter.rect_filled(mark, CornerRadius::same(3), fill);
        }
        let head = Stroke::new(1.5, studio_style::TEAL);
        painter.vline(middle(self.shown), area.y_range(), head);

        let x = response.interact_pointer_pos()?.x;
        let frame = ((x - start) / self.width).clamp(0., self.frames as f32 - 1.) as u32;
        if response.clicked() || response.drag_stopped() {
            Some(Pointed::Picked(frame))
        } else {
            (response.dragged() && !self.still).then_some(Pointed::At(frame))
        }
    }
}
