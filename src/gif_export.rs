use crate::{
    gpu::{self, CanvasDims, PaintGpu},
    CanvasProjection,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

pub const FRAME_COUNT: usize = 48;
pub const ORBIT_FRAMES: usize = 80;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Tilt,
    Sweep,
    Orbit,
}

const FRAME_DELAY_CS: u16 = 20;

#[derive(Clone, Copy)]
pub struct Options {
    pub motion: Motion,
    pub orbit_radius: f32,
    pub reverse: bool,
    pub angle_offset: f32,
    pub sweep_span: f32,
    pub tilt_span: f32,
    pub delay_cs: u16,
    pub max_edge: u32,
    pub reflection_only: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            motion: Motion::Tilt,
            orbit_radius: 8.0,
            reverse: false,
            angle_offset: 0.0,
            sweep_span: 60.0,
            tilt_span: 9.0,
            delay_cs: FRAME_DELAY_CS,
            max_edge: 480,
            reflection_only: false,
        }
    }
}

pub struct Settings {
    pub source: CanvasDims,
    pub delay_cs: u16,
    pub light_angles: Option<Vec<f32>>,
    pub light_elevation: f32,
    pub angles: Vec<egui::Vec2>,
    pub reflection_only: bool,
}

impl Settings {
    pub fn fitted(&self, rect: egui::Rect) -> egui::Rect {
        let size = rect.size();
        let center = rect.center();
        // Fit the widest projected corner across the loop without changing zoom per frame.
        let extent = self
            .angles
            .iter()
            .filter_map(|&angle| CanvasProjection::tilted(rect, angle))
            .map(|projection| {
                let bounds = projection.bounds();
                ((bounds.max - center).max(center - bounds.min) * 2.0 / size).max_elem()
            })
            .fold(1.0_f32, f32::max);
        egui::Rect::from_center_size(rect.center(), size * (0.92 / extent))
    }

    pub fn new(paint: &PaintGpu, options: Options) -> Self {
        let dims = paint.dims;
        let longest = dims.width.max(dims.height);
        let edge = longest.min(options.max_edge.clamp(1, 640));
        let scale = |v: u32| ((v * edge + longest / 2) / longest).max(1);
        // Shift the center inward near a tilt limit so the sweep stays smooth.
        let half_span = options.tilt_span * 0.5;
        let center_limit = egui::Vec2::splat(45.0 - half_span);
        let center = paint.canvas_tilt.clamp(-center_limit, center_limit);
        let sweep =
            |index: usize| (std::f32::consts::TAU * index as f32 / FRAME_COUNT as f32).cos();
        let start = paint.lighting.light_angle_deg + options.angle_offset;
        let turn = if options.reverse { -360.0 } else { 360.0 };
        let light_angles = match options.motion {
            Motion::Tilt => None,
            Motion::Sweep => Some(
                (0..FRAME_COUNT)
                    .map(|i| (start - 0.5 * options.sweep_span * sweep(i)).rem_euclid(360.0))
                    .collect::<Vec<_>>(),
            ),
            Motion::Orbit => Some(
                (0..ORBIT_FRAMES)
                    .map(|i| (start + turn * i as f32 / ORBIT_FRAMES as f32).rem_euclid(360.0))
                    .collect(),
            ),
        };
        let angles = match &light_angles {
            Some(path) => vec![paint.canvas_tilt; path.len()],
            None => (0..FRAME_COUNT)
                .map(|i| center - egui::Vec2::splat(half_span * sweep(i)))
                .collect(),
        };
        Self {
            angles,
            light_angles,
            delay_cs: options.delay_cs,
            light_elevation: if options.motion == Motion::Orbit {
                90.0 - options.orbit_radius
            } else {
                paint.lighting.light_elevation_deg
            },
            source: CanvasDims {
                width: scale(dims.width),
                height: scale(dims.height),
            },
            reflection_only: options.reflection_only,
        }
    }
}

pub fn save_async(
    path: PathBuf,
    settings: Settings,
    frames: Vec<wgpu::Buffer>,
) -> Receiver<Result<PathBuf, String>> {
    let readbacks: Vec<_> = frames.into_iter().map(PaintGpu::map_bytes_async).collect();
    let (done, result) = mpsc::channel();
    std::thread::spawn(move || {
        let result = write_gif(&path, &settings, readbacks).map(|()| path);
        let _ = done.send(result);
    });
    result
}

fn project_frame(pixels: &[u8], dims: CanvasDims, rect: egui::Rect, tilt: egui::Vec2) -> Vec<u8> {
    let size = egui::vec2(dims.width as f32, dims.height as f32);
    let projection = CanvasProjection::tilted(rect, tilt);
    let mut projected = Vec::with_capacity(pixels.len());
    for y in 0..dims.height {
        for x in 0..dims.width {
            let point = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
            let uv = match projection {
                Some(projection) => projection.unproject(point),
                None => Some((point - rect.min) / rect.size()),
            };
            if let Some(uv) =
                uv.filter(|uv| (0.0..1.0).contains(&uv.x) && (0.0..1.0).contains(&uv.y))
            {
                let sample = (uv * size - egui::Vec2::splat(0.5))
                    .clamp(egui::Vec2::ZERO, size - egui::Vec2::splat(1.0));
                let x0 = sample.x as usize;
                let y0 = sample.y as usize;
                let x1 = (x0 + 1).min(dims.width as usize - 1);
                let y1 = (y0 + 1).min(dims.height as usize - 1);
                let weights = [sample.x.fract(), sample.y.fract()];
                let at = |x, y| (y * dims.width as usize + x) * 4;
                let lerp = |a: f32, b: f32, f: f32| a + (b - a) * f;
                for c in 0..4 {
                    let p = |x, y| f32::from(pixels[at(x, y) + c]);
                    let top = lerp(p(x0, y0), p(x1, y0), weights[0]);
                    let bottom = lerp(p(x0, y1), p(x1, y1), weights[0]);
                    projected.push(lerp(top, bottom, weights[1]).round() as u8);
                }
            } else {
                projected.extend_from_slice(&[16, 21, 28, 255]);
            }
        }
    }
    projected
}

fn write_gif(
    path: &Path,
    settings: &Settings,
    readbacks: Vec<Receiver<Result<Vec<u8>, String>>>,
) -> Result<(), String> {
    let dims = settings.source;
    let directory = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(directory).map_err(|err| err.to_string())?;
    let size = egui::vec2(dims.width as f32, dims.height as f32);
    let fitted = settings.fitted(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
    let mut frames = Vec::with_capacity(settings.angles.len());
    let mut samples = Vec::new();
    let stride = ((dims.width * dims.height) as usize / 4096).max(1);
    for (index, (readback, angle)) in readbacks
        .into_iter()
        .zip(settings.angles.iter().copied())
        .enumerate()
    {
        let bytes = readback.recv().map_err(|err| err.to_string())??;
        let frame = project_frame(&gpu::unpad_rgba(&bytes, dims), dims, fitted, angle);
        for px in frame.chunks_exact(4).skip(index % stride).step_by(stride) {
            samples.extend_from_slice(px);
        }
        frames.push(frame);
    }
    // A single palette across every frame gives stable colors as the highlight moves.
    let quantizer = color_quant::NeuQuant::new(5, 256, &samples);
    let palette = quantizer.color_map_rgb();
    let mut encoder = gif::Encoder::new(
        temp.as_file_mut(),
        dims.width as u16,
        dims.height as u16,
        &palette,
    )
    .map_err(|err| err.to_string())?;
    encoder
        .set_repeat(gif::Repeat::Infinite)
        .map_err(|err| err.to_string())?;
    for frame in frames {
        let indices: Vec<u8> = frame
            .chunks_exact(4)
            .map(|px| quantizer.index_of(px) as u8)
            .collect();
        let mut indexed =
            gif::Frame::from_indexed_pixels(dims.width as u16, dims.height as u16, indices, None);
        indexed.delay = settings.delay_cs;
        encoder
            .write_frame(&indexed)
            .map_err(|err| err.to_string())?;
    }
    encoder.into_inner().map_err(|err| err.to_string())?;
    temp.persist(path).map_err(|err| err.to_string())?;
    Ok(())
}

impl Options {
    pub fn frames(self) -> usize {
        if self.motion == Motion::Orbit {
            ORBIT_FRAMES
        } else {
            FRAME_COUNT
        }
    }
}

pub struct Preview {
    pub next: Instant,
    pub playing: bool,
    pub frame: usize,
    texture: Option<(wgpu::Texture, egui::TextureId)>,
}

pub fn preview_texture(device: &wgpu::Device, dims: CanvasDims) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("GIF preview"),
        size: wgpu::Extent3d {
            width: dims.width,
            height: dims.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

impl Preview {
    pub fn new() -> Self {
        Self {
            next: Instant::now(),
            playing: true,
            frame: 0,
            texture: None,
        }
    }
    pub fn restart(&mut self, delay: u16) {
        self.frame = 0;
        self.playing = true;
        self.next = Instant::now() + Duration::from_millis(delay as u64 * 10);
    }
    pub fn render(
        &self,
        paint: &mut PaintGpu,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        options: Options,
    ) {
        if let Some((texture, _)) = &self.texture {
            let settings = Settings::new(paint, options);
            if texture.width() == settings.source.width
                && texture.height() == settings.source.height
            {
                paint.preview_gif_frame(queue, encoder, &settings, self.frame, texture);
            }
        }
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        o: &mut Options,
        paint: &PaintGpu,
        device: &wgpu::Device,
        renderer: &mut egui_wgpu::Renderer,
    ) -> bool {
        use egui::{vec2, Color32, Rect, Slider};
        let screen = ui.ctx().screen_rect();
        let width = (screen.width() - 60.).clamp(320., 540.);
        ui.set_width(width);
        ui.horizontal(|ui| {
            for (mode, label) in [
                (Motion::Tilt, "Tilt canvas"),
                (Motion::Sweep, "Sweep light"),
                (Motion::Orbit, "Orbit light"),
            ] {
                if ui.selectable_value(&mut o.motion, mode, label).changed() {
                    self.restart(o.delay_cs);
                }
            }
            if ui.button("Reset motion").clicked() {
                *o = Options {
                    motion: o.motion,
                    max_edge: o.max_edge,
                    reflection_only: o.reflection_only,
                    ..Default::default()
                };
                self.restart(o.delay_cs);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Longest edge");
            for size in [320, 480, 640] {
                ui.selectable_value(&mut o.max_edge, size, format!("{size} px"));
            }
            ui.checkbox(&mut o.reflection_only, "Reflection only");
        });
        let frames = o.frames();
        ui.horizontal(|ui| {
            if ui
                .button(if self.playing { "Pause" } else { "Play" })
                .clicked()
            {
                self.playing = !self.playing;
                self.next = Instant::now() + Duration::from_millis(o.delay_cs as u64 * 10);
            }
            ui.spacing_mut().slider_width = width - 206.;
            if ui
                .add(Slider::new(&mut self.frame, 0..=frames - 1).show_value(false))
                .changed()
            {
                self.playing = false;
            }
            ui.label(format!("Frame {} / {frames}", self.frame + 1));
        });
        ui.spacing_mut().slider_width = width - 216.;
        let mut seconds = o.delay_cs as f32 * frames as f32 / 100.;
        if ui
            .add(
                Slider::new(&mut seconds, frames as f32 * 0.08..=frames as f32 * 0.5)
                    .step_by(frames as f64 / 100.)
                    .suffix(" s")
                    .text("Loop duration"),
            )
            .changed()
        {
            o.delay_cs = (seconds * 100. / frames as f32).round() as u16;
            self.next = Instant::now() + Duration::from_millis(o.delay_cs as u64 * 10);
        }
        // Reserve the right of the motion controls for the light path.
        let controls_top = ui.cursor().min.y;
        if o.motion != Motion::Tilt {
            ui.spacing_mut().slider_width = width - 264.;
        }
        match o.motion {
            Motion::Tilt => {
                ui.add(
                    Slider::new(&mut o.tilt_span, 1.0..=90.0)
                        .suffix("°")
                        .text("Tilt travel"),
                );
            }
            Motion::Sweep => {
                ui.add(
                    Slider::new(&mut o.sweep_span, 2.0..=180.0)
                        .suffix("°")
                        .text("Sweep travel"),
                );
            }
            Motion::Orbit => {
                ui.add(
                    Slider::new(&mut o.orbit_radius, 1.0..=60.0)
                        .suffix("°")
                        .text("Orbit radius"),
                )
                .on_hover_text("Smaller angles place the light closer to directly overhead.");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut o.reverse, "Counterclockwise");
                    ui.label(format!("{:.1}° elevation", 90.0 - o.orbit_radius));
                });
            }
        }
        if o.motion != Motion::Tilt {
            ui.add(
                Slider::new(&mut o.angle_offset, -180.0..=180.0)
                    .suffix("°")
                    .text("Direction offset"),
            );
            if !paint.lighting.enabled {
                ui.label("Lighting is enabled for this export only.");
            }
        }
        let settings = Settings::new(paint, *o);
        if let Some(angles) = &settings.light_angles {
            let center = egui::pos2(ui.max_rect().right() - 24., controls_top + 23.);
            let (sin, cos) = angles[self.frame].to_radians().sin_cos();
            let radius = (90. - settings.light_elevation).to_radians().sin() * 21.;
            let painter = ui.painter();
            painter.circle_stroke(
                center,
                21.,
                egui::Stroke::new(1., crate::studio_style::BRONZE),
            );
            if o.motion == Motion::Orbit {
                painter.circle_stroke(center, radius, egui::Stroke::new(1., Color32::GRAY));
            }
            painter.circle_filled(
                center + vec2(sin, -cos) * radius,
                2.5,
                Color32::from_rgb(255, 211, 117),
            );
        }
        let dims = settings.source;
        if self
            .texture
            .as_ref()
            .is_none_or(|(t, _)| t.width() != dims.width || t.height() != dims.height)
        {
            let t = preview_texture(device, dims);
            let view = t.create_view(&Default::default());
            let id = if let Some((_, id)) = self.texture.take() {
                renderer.update_egui_texture_from_wgpu_texture(
                    device,
                    &view,
                    wgpu::FilterMode::Linear,
                    id,
                );
                id
            } else {
                renderer.register_native_texture(device, &view, wgpu::FilterMode::Linear)
            };
            self.texture = Some((t, id));
        }
        let id = self.texture.as_ref().unwrap().1;
        let size = vec2(dims.width as f32, dims.height as f32);
        let height = (screen.height() - 338.).clamp(100., 540.);
        let scale = (width / size.x).min(height / size.y);
        let (stage, _) = ui.allocate_exact_size(vec2(width, size.y * scale), egui::Sense::hover());
        let rect = Rect::from_center_size(stage.center(), size * scale);
        let fitted = settings.fitted(rect);
        let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0., Color32::from_rgb(16, 21, 28));
        if let Some(projection) = CanvasProjection::tilted(fitted, settings.angles[self.frame]) {
            crate::paint_tilted_canvas(&painter, id, uv, projection, false);
        } else {
            painter.image(id, fitted, uv, Color32::WHITE);
        }
        ui.horizontal(|ui| {
            let save = ui.button("Save GIF…").clicked();
            ui.weak("Live preview before GIF color reduction");
            save
        })
        .inner
    }
}
