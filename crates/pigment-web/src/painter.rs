//! The painting session behind the page: tools, strokes, undo and frames.

use crate::{
    cabinet::PIGMENTS,
    gpu::{
        encode_png, holds_paint, unpad_rgba, Brush, BrushService, CanvasDims, Command, Dab,
        ExportKind, Lighting, PaintGpu, Surface, MAX_COMMANDS,
    },
    screen::Screen,
    stroke::{Sample, Source, Stroke},
    workbench::{Workbench, CUSTOM_JAR_COUNT},
};
use std::sync::{Arc, Mutex, MutexGuard};
use wasm_bindgen::prelude::*;

const SIDE: u32 = 1024;
/// `paint.wgsl` binds this many storage buffers. WebGPU promises only eight.
const STORAGE_BUFFERS: u32 = 10;
/// One row beside the palette holds the color of every brush lane, then of every custom jar.
const SAMPLES_LEFT: u32 = 512;
const FIRST_JAR: usize = 544 - SAMPLES_LEFT as usize;
const SAMPLES: CanvasDims = CanvasDims {
    width: (FIRST_JAR + CUSTOM_JAR_COUNT) as u32,
    height: 1,
};
/// Frames that may wait for the graphics card before the next one is held back.
const MOST_WAITING: usize = 2;

/// wgpu asks for callbacks that could move to another thread. A page has only one.
fn locked<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now() -> f64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map_or(0., |performance| performance.now())
}

/// Finished frames, as the page reads them: encode time, then input to finished paint.
#[derive(Default)]
struct Timings {
    waiting: usize,
    frames: Vec<f64>,
    idle: Vec<wgpu::Buffer>,
}

#[wasm_bindgen]
pub struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    canvas: Screen,
    palette: Screen,
    paint: PaintGpu,
    commands: Vec<Command>,
    stroke: Option<Stroke>,
    brush: Brush,
    workbench: Workbench,
    undo_depth: usize,
    load_result: Option<std::sync::mpsc::Receiver<Result<Vec<u8>, String>>>,
    sample_point: Option<([u32; 3], Arc<Mutex<bool>>)>,
    retries: u8,
    /// The light moved, so the whole canvas needs shading again.
    relight: bool,
    /// The paint on the brushes or in the jars changed, so the page needs the colors again.
    samples_changed: bool,
    /// The row of brush and jar colors as RGBA. Alpha is zero on an empty brush lane.
    samples: Arc<Mutex<Vec<u8>>>,
    /// When the oldest input that is not painted yet arrived.
    input_at: Option<f64>,
    timings: Arc<Mutex<Timings>>,
    errors: Arc<Mutex<Vec<String>>>,
}

#[wasm_bindgen]
impl Painter {
    pub async fn create(
        canvas: web_sys::HtmlCanvasElement,
        palette: web_sys::HtmlCanvasElement,
    ) -> Result<Painter, JsError> {
        std::panic::set_hook(Box::new(|info| {
            web_sys::console::error_1(&info.to_string().into());
        }));
        let dims = CanvasDims::new(SIDE, SIDE);
        canvas.set_width(dims.width);
        canvas.set_height(dims.height);
        let [_, _, palette_width, palette_height] = dims.palette_bounds();
        palette.set_width(palette_width);
        palette.set_height(palette_height);
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            ..Default::default()
        });
        let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas))?;
        let palette = instance.create_surface(wgpu::SurfaceTarget::Canvas(palette))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .ok_or_else(|| JsError::new("This browser found no graphics card for WebGPU."))?;
        let offered = adapter.limits().max_storage_buffers_per_shader_stage;
        if offered < STORAGE_BUFFERS {
            return Err(JsError::new(&format!(
                "The paint needs {STORAGE_BUFFERS} storage buffers, and this device offers {offered}."
            )));
        }
        // Everything else fits the limits that every WebGPU device has.
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("Pigment GPU"),
                    required_limits: wgpu::Limits {
                        max_storage_buffers_per_shader_stage: STORAGE_BUFFERS,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                None,
            )
            .await?;
        let errors = Arc::new(Mutex::new(Vec::new()));
        let seen = errors.clone();
        device.on_uncaptured_error(Box::new(move |error| {
            web_sys::console::error_1(&error.to_string().into());
            locked(&seen).push(error.to_string());
        }));

        let lost = errors.clone();
        device.set_device_lost_callback(move |_, reason| {
            locked(&lost).push(format!("Device lost: {reason}"))
        });
        let mut paint = PaintGpu::new_sized(&device, dims.width, dims.height);
        let workbench = Workbench::default();
        paint.lighting = workbench.lighting;
        paint.neural_gloss = true;
        let mut screen = |surface, part| Screen::new(surface, &adapter, &device, &mut paint, part);
        let canvas = screen(surface, dims.canvas_bounds());
        let palette = screen(palette, dims.palette_bounds());
        let mut commands = vec![Command::Initialize];
        for (slot, pigment) in PIGMENTS.iter().enumerate() {
            commands.push(Command::EquipRack(slot, pigment.recipe));
        }
        let mut painter = Self {
            device,
            queue,
            canvas,
            palette,
            paint,
            commands,
            stroke: None,
            brush: Brush::Round,
            workbench,
            undo_depth: 0,
            load_result: None,
            sample_point: None,
            retries: 0,
            relight: false,
            samples_changed: true,
            samples: Default::default(),
            input_at: None,
            timings: Default::default(),
            errors,
        };
        // The first stroke should leave paint.
        if let Some(blue) = PIGMENTS.iter().position(|p| p.id == "phthalo_blue") {
            painter.load_brush(blue);
            painter.load_brush(blue);
        }
        Ok(painter)
    }

    /// Slot, name and color of each pigment in the free racks, as JSON.
    pub fn pigments() -> String {
        let shown: Vec<_> = PIGMENTS
            .iter()
            .enumerate()
            .filter(|(_, pigment)| pigment.group == crate::cabinet::PigmentGroup::Essentials)
            .map(|(slot, pigment)| {
                serde_json::json!({"slot": slot, "name": pigment.name, "rgb": crate::pigment::rgb(pigment.recipe)})
            })
            .collect();
        serde_json::Value::from(shown).to_string()
    }

    pub fn brushes() -> Vec<String> {
        Brush::ALL
            .iter()
            .map(|brush| format!("{brush:?}"))
            .collect()
    }

    pub fn pick_brush(&mut self, index: usize) {
        self.end();
        if let Some(brush) = Brush::ALL.get(index) {
            self.brush = *brush;
        }
    }

    pub fn set_size(&mut self, diameter: f32) {
        self.workbench.sizes[self.brush.size_index()] = diameter.clamp(4., 300.);
    }

    pub fn size(&self) -> f32 {
        self.workbench.sizes[self.brush.size_index()]
    }

    /// How full each brush is, from 0 to 1.
    pub fn loads(&self) -> Vec<f32> {
        self.workbench.session.loads.to_vec()
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_depth
    }

    pub fn dip(&mut self, slot: usize) {
        self.end();
        self.snapshot();
        self.load_brush(slot);
    }

    fn load_brush(&mut self, slot: usize) {
        let Some(&material) = self.paint.rack_sheen.get(slot) else {
            return;
        };
        self.add_load();
        self.commands.push(Command::ServiceMaterial(
            self.brush,
            BrushService::DipRack(slot),
            material,
        ));
        self.samples_changed = true;
    }

    /// The color of the paint on each brush as RGBA. Alpha is zero while a brush is clean.
    pub fn brush_colors(&self) -> Vec<u8> {
        let lanes = locked(&self.samples);
        let color = |brush: &Brush| {
            let lane = brush.load_start() as usize + usize::from(brush.is_directional());
            lanes.get(lane * 4..lane * 4 + 4).unwrap_or(&[0; 4])
        };
        Brush::ALL.iter().flat_map(color).copied().collect()
    }

    /// Promises one byte: 1 if a jar can be filled at this point, 0 if there is no paint.
    pub fn has_paint(&mut self, palette: bool, x: f32, y: f32) -> Result<js_sys::Promise, JsError> {
        self.end();
        self.paint_waiting()?;
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let point = [x as u32, y as u32];
        let sample =
            self.paint
                .swatch_readback(&self.device, &mut encoder, surface(palette), point);
        self.queue.submit([encoder.finish()]);
        let verified = Arc::new(Mutex::new(false));
        self.sample_point = Some(([palette as u32, point[0], point[1]], verified.clone()));
        Ok(read(sample, move |masses| {
            let found = holds_paint(masses);
            *locked(&verified) = found;
            Ok(vec![found.into()])
        }))
    }

    /// Fills the next free jar with the paint at a point on the canvas or the palette. Returns
    /// its slot, or nothing on stale, empty or unverified samples or a full shelf. Ask `has_paint` first.
    pub fn fill_jar(&mut self, palette: bool, x: f32, y: f32) -> Option<usize> {
        let (point, verified) = self.sample_point.take()?;
        if point != [palette as u32, x as u32, y as u32] || !*locked(&verified) {
            return None;
        }
        let slot = self.workbench.session.jars.iter().position(|full| !full)?;
        self.end();
        self.snapshot();
        self.workbench.session.jars[slot] = true;
        self.commands.push(Command::SaveSwatch(
            slot,
            surface(palette),
            [x as u32, y as u32],
        ));
        self.samples_changed = true;
        Some(slot)
    }

    pub fn dip_jar(&mut self, slot: usize) {
        if !self.jar_is_full(slot) {
            return;
        }
        self.end();
        self.snapshot();
        self.add_load();
        self.commands
            .push(Command::Service(self.brush, BrushService::DipCustom(slot)));
        self.samples_changed = true;
    }

    pub fn empty_jar(&mut self, slot: usize) {
        if !self.jar_is_full(slot) {
            return;
        }
        self.end();
        self.snapshot();
        self.workbench.session.jars[slot] = false;
        self.commands.push(Command::RemoveSwatch(slot));
        self.samples_changed = true;
    }

    /// Four numbers for each full jar: its slot, then red, green and blue.
    pub fn jars(&self) -> Vec<u8> {
        let samples = locked(&self.samples);
        (0..CUSTOM_JAR_COUNT)
            .filter(|&slot| self.jar_is_full(slot))
            .flat_map(|slot| {
                let at = (FIRST_JAR + slot) * 4;
                let color = samples.get(at..at + 3).unwrap_or(&[0; 3]);
                [slot as u8, color[0], color[1], color[2]]
            })
            .collect()
    }

    pub fn clean_brush(&mut self) {
        self.end();
        self.snapshot();
        self.workbench.session.loads[self.brush.index()] = 0.;
        self.commands
            .push(Command::Service(self.brush, BrushService::Wipe(0.)));
        self.samples_changed = true;
    }

    pub fn dry(&mut self) {
        self.end();
        self.snapshot();
        self.commands.push(Command::DryCanvas);
    }

    pub fn clear(&mut self) {
        self.end();
        self.snapshot();
        self.commands.push(Command::Clear(Surface::Canvas));
    }

    pub fn clear_palette(&mut self) {
        self.end();
        self.snapshot();
        self.commands.push(Command::Clear(Surface::Palette));
    }

    /// Where the light comes from, in degrees clockwise from the top, and how high it stands.
    pub fn light(&self) -> Vec<f32> {
        let light = self.paint.lighting;
        vec![light.light_angle_deg, light.light_elevation_deg]
    }

    pub fn set_light(&mut self, angle: f32, elevation: f32) {
        self.paint.lighting.light_angle_deg = angle.rem_euclid(360.);
        self.paint.lighting.light_elevation_deg = elevation.clamp(15., 75.);
        self.relight = true;
    }

    pub fn reset_light(&mut self) {
        let light = Lighting::default();
        self.set_light(light.light_angle_deg, light.light_elevation_deg);
    }

    pub fn undo(&mut self) {
        self.end();
        self.sample_point = None;
        self.load_result = None;
        if self.undo_depth > 0 && self.workbench.undo() {
            self.undo_depth -= 1;
            self.commands.push(Command::Undo);
            self.samples_changed = true;
        }
    }

    /// Starts a stroke on the canvas or the palette, in pixels from its corner. `at` is the
    /// time of the input, on the page's clock.
    pub fn begin(&mut self, pen: bool, palette: bool, x: f32, y: f32, pressure: f32, at: f64) {
        self.end();
        self.snapshot();
        self.input_at.get_or_insert(at);
        let surface = surface(palette);
        self.use_paint(surface, 1, pressure);
        self.stroke = Some(Stroke::start_full_dims(
            if pen { Source::Pen } else { Source::Mouse },
            sample(x, y, pressure, at),
            self.size(),
            surface,
            self.brush,
            self.workbench.angle.to_radians(),
            // As on the desktop, a brush follows its path only on the canvas.
            surface == Surface::Canvas,
            self.workbench.session.loads[self.brush.index()],
            self.paint.tile,
            true,
            self.paint.dims,
            &mut self.commands,
        ));
    }

    pub fn extend(&mut self, x: f32, y: f32, pressure: f32, at: f64) {
        let Some(stroke) = &mut self.stroke else {
            return;
        };
        self.input_at.get_or_insert(at);
        let before = self.commands.len();
        let surface = stroke.surface;
        stroke.extend(sample(x, y, pressure, at), &mut self.commands);
        self.use_paint(surface, self.commands.len() - before, pressure);
    }

    pub fn end(&mut self) {
        if let Some(stroke) = self.stroke.take() {
            let surface = stroke.surface;
            let before = self.commands.len();
            stroke.finish(&mut self.commands);
            self.use_paint(surface, self.commands.len() - before, 1.);
            // Setting the flow that is already off samples the brush colors again.
            self.commands.push(Command::AutoFlow(self.brush, false));
            self.samples_changed = true;
        }
    }

    /// Paints what arrived since the last frame. Call it once per animation frame. Input
    /// waits here while the graphics card is behind. Returns whether it drew anything.
    pub fn frame(&mut self) -> Result<bool, JsError> {
        if let Some(Ok(Ok(bytes))) = self.load_result.as_ref().map(|r| r.try_recv()) {
            for brush in Brush::ALL {
                let lanes = brush.load_lanes();
                let stride = crate::gpu::PIGMENT_BYTES;
                let mass: f32 = bytes[lanes.start as usize * stride..lanes.end as usize * stride]
                    .chunks_exact(stride)
                    .flat_map(|p| p[..32].chunks_exact(4))
                    .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                    .sum();
                self.workbench.session.loads[brush.index()] = (mass / 184000.).clamp(0., 1.);
            }
            self.load_result = None;
        }
        if locked(&self.timings).waiting >= MOST_WAITING {
            return Ok(false);
        }
        self.paint_waiting()
    }

    fn paint_waiting(&mut self) -> Result<bool, JsError> {
        if std::mem::take(&mut self.relight) {
            let whole = Dab::operation(self.paint.dims.canvas_bounds(), 1);
            self.commands.push(Command::Dab(whole));
        }
        if self.commands.is_empty() {
            return Ok(false);
        }
        let started = now();
        let commands = std::mem::take(&mut self.commands);
        let mut steps = commands.chunks(MAX_COMMANDS).peekable();
        while let Some(step) = steps.next() {
            let mut encoder = self.device.create_command_encoder(&Default::default());
            self.paint
                .encode(&self.device, &self.queue, &mut encoder, step);
            let mut last = None;
            if steps.peek().is_none() {
                let changes = self.paint.take_changes();
                let mut failed = None;
                for (screen, changed) in [
                    (&self.canvas, changes.canvas),
                    (&self.palette, changes.palette),
                ] {
                    if changed {
                        if let Err(e) = screen.draw(&mut encoder) {
                            failed = Some(e)
                        }
                    }
                }
                // Always submit the paint, even when presentation must be retried.
                if let Some(e) = failed {
                    self.retries += 1;
                    if self.retries < 3 {
                        self.relight = true;
                    } else {
                        locked(&self.errors).push(e);
                        self.retries = 0;
                    }
                } else {
                    self.retries = 0;
                }
                let colors = std::mem::take(&mut self.samples_changed)
                    .then(|| self.copy_samples(&mut encoder));
                let mass = colors
                    .as_ref()
                    .map(|_| self.paint.readback_brush_state(&self.device, &mut encoder));
                last = Some((self.copy_fence(&mut encoder), colors, mass));
            }
            self.queue.submit([encoder.finish()]);
            if let Some((fence, colors, mass)) = last {
                if let Some(buffer) = mass {
                    self.load_result = Some(PaintGpu::map_bytes_async(buffer));
                }
                for _ in 0..self.paint.trim_history(256 << 20) {
                    self.workbench.history.pop_front();
                    self.undo_depth = self.undo_depth.saturating_sub(1);
                }
                self.watch(fence, started);
                if let Some(colors) = colors {
                    self.read_samples(colors);
                }
            }
        }
        Ok(true)
    }

    /// Fills the canvas and the brush as the desktop's `--benchmark` does.
    pub fn seed_benchmark(&mut self) {
        self.end();
        self.sample_point = None;
        self.set_size(64.);
        self.commands.extend([
            Command::SeedBenchmark,
            Command::Service(self.brush, BrushService::Load(0)),
        ]);
    }

    pub fn is_idle(&self) -> bool {
        self.commands.is_empty() && !self.relight && locked(&self.timings).waiting == 0
    }

    /// Three numbers for each finished frame, in milliseconds: encoding, submitting until the
    /// paint is finished, and oldest input until the paint is finished (-1 without input).
    pub fn take_timings(&self) -> Vec<f64> {
        std::mem::take(&mut locked(&self.timings).frames)
    }

    pub fn take_errors(&self) -> Vec<String> {
        std::mem::take(&mut locked(&self.errors))
    }

    /// The painting as the bytes of a PNG file, written like the desktop's export. Without the
    /// linen when `transparent` is set.
    pub fn png(&mut self, transparent: bool) -> Result<js_sys::Promise, JsError> {
        self.end();
        self.paint_waiting()?;
        let kind = if transparent {
            ExportKind::Transparent
        } else {
            ExportKind::Color
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let buffer = self
            .paint
            .readback_kind(&self.device, &self.queue, &mut encoder, kind);
        self.queue.submit([encoder.finish()]);
        let dims = self.paint.dims;
        Ok(read(buffer, move |rows| {
            let mut file = Vec::new();
            encode_png(&mut file, &unpad_rgba(rows, dims), dims, kind.is_srgb())?;
            Ok(file)
        }))
    }

    /// The painting or the palette as RGBA bytes. Checks compare them with the desktop's.
    pub fn pixels(&mut self, palette: bool) -> Result<js_sys::Promise, JsError> {
        self.paint_waiting()?;
        let [x, y, width, height] = if palette {
            self.paint.dims.palette_bounds()
        } else {
            self.paint.dims.canvas_bounds()
        };
        let part = CanvasDims { width, height };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let buffer = self
            .paint
            .readback_region(&self.device, &mut encoder, x, y, part);
        self.queue.submit([encoder.finish()]);
        Ok(read(buffer, move |rows| Ok(unpad_rgba(rows, part))))
    }
}

fn surface(palette: bool) -> Surface {
    if palette {
        Surface::Palette
    } else {
        Surface::Canvas
    }
}

/// Hands the page what `finish` makes of the bytes in `buffer`, once they are there.
fn read(
    buffer: wgpu::Buffer,
    finish: impl FnOnce(&[u8]) -> Result<Vec<u8>, String> + Send + 'static,
) -> js_sys::Promise {
    let mut finish = Some(finish);
    js_sys::Promise::new(&mut |resolve, reject| {
        let Some(finish) = finish.take() else {
            return;
        };
        let copy = buffer.clone();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let bytes = result
                    .map_err(|error| error.to_string())
                    .and_then(|()| finish(&copy.slice(..).get_mapped_range()));
                let _ = match bytes {
                    Ok(bytes) => resolve.call1(
                        &JsValue::NULL,
                        &js_sys::Uint8Array::from(bytes.as_slice()).into(),
                    ),
                    Err(error) => reject.call1(&JsValue::NULL, &error.into()),
                };
            });
    })
}

impl Painter {
    fn jar_is_full(&self, slot: usize) -> bool {
        self.workbench.session.jars.get(slot) == Some(&true)
    }

    /// Every dip adds a quarter, as on the desktop.
    fn add_load(&mut self) {
        let load = &mut self.workbench.session.loads[self.brush.index()];
        *load = (*load + 0.25).min(1.);
    }

    fn snapshot(&mut self) {
        self.sample_point = None;
        self.load_result = None;
        let limit = self.paint.dims.max_history();
        if self.undo_depth == limit {
            self.workbench.history.pop_front();
        }
        self.undo_depth = (self.undo_depth + 1).min(limit);
        self.workbench.snapshot();
        self.commands.push(Command::Snapshot);
    }

    /// The load meter runs down with each contact on the canvas, as on the desktop.
    fn use_paint(&mut self, surface: Surface, contacts: usize, pressure: f32) {
        if surface == Surface::Palette {
            return;
        }
        let size = (self.size() / 64.).clamp(0.4, 2.);
        let used = (0.0008 * size * pressure).min(0.002) * contacts as f32;
        let load = &mut self.workbench.session.loads[self.brush.index()];
        *load = (*load - used).max(0.);
    }

    fn copy_samples(&self, encoder: &mut wgpu::CommandEncoder) -> wgpu::Buffer {
        let y = self.paint.dims.height;
        self.paint
            .readback_region(&self.device, encoder, SAMPLES_LEFT, y, SAMPLES)
    }

    fn read_samples(&self, copy: wgpu::Buffer) {
        let colors = self.samples.clone();
        let buffer = copy.clone();
        copy.slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                if result.is_ok() {
                    *locked(&colors) = unpad_rgba(&buffer.slice(..).get_mapped_range(), SAMPLES);
                }
            });
    }

    /// wgpu cannot report finished work in a browser yet. Mapping a small buffer that the
    /// same submission writes tells as much.
    fn copy_fence(&self, encoder: &mut wgpu::CommandEncoder) -> wgpu::Buffer {
        let fence = locked(&self.timings).idle.pop().unwrap_or_else(|| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Frame fence"),
                size: 4,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        });
        encoder.clear_buffer(&fence, 0, None);
        fence
    }

    fn watch(&mut self, fence: wgpu::Buffer, started: f64) {
        let submitted = now();
        let input = self.input_at.take();
        locked(&self.timings).waiting += 1;
        let timings = self.timings.clone();
        let buffer = fence.clone();
        fence
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let mut timings = locked(&timings);
                timings.waiting -= 1;
                if result.is_ok() {
                    buffer.unmap();
                    timings.idle.push(buffer);
                    let done = now();
                    let since_input = input.map_or(-1., |at| done - at);
                    timings
                        .frames
                        .extend([submitted - started, done - submitted, since_input]);
                }
            });
    }
}

fn sample(x: f32, y: f32, pressure: f32, at: f64) -> Sample {
    Sample {
        point: egui::pos2(x, y),
        pressure,
        timestamp_ms: at as u32,
        angle: None,
    }
}
