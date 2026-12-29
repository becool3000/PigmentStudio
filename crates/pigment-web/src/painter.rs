//! The painting session behind the page: tools, strokes, undo and frames.

use crate::{
    cabinet::PIGMENTS,
    gpu::{Brush, BrushService, CanvasDims, Command, PaintGpu, Surface, MAX_COMMANDS},
    screen::Screen,
    stroke::{Sample, Source, Stroke},
    workbench::Workbench,
};
use std::sync::{Arc, Mutex, MutexGuard};
use wasm_bindgen::prelude::*;

const SIDE: u32 = 1024;
/// `paint.wgsl` binds this many storage buffers. WebGPU promises only eight.
const STORAGE_BUFFERS: u32 = 10;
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
    screen: Screen,
    paint: PaintGpu,
    commands: Vec<Command>,
    stroke: Option<Stroke>,
    brush: Brush,
    workbench: Workbench,
    undo_depth: usize,
    /// When the oldest input that is not painted yet arrived.
    input_at: Option<f64>,
    timings: Arc<Mutex<Timings>>,
    errors: Arc<Mutex<Vec<String>>>,
}

#[wasm_bindgen]
impl Painter {
    pub async fn create(canvas: web_sys::HtmlCanvasElement) -> Result<Painter, JsError> {
        std::panic::set_hook(Box::new(|info| {
            web_sys::console::error_1(&info.to_string().into());
        }));
        let dims = CanvasDims::new(SIDE, SIDE);
        canvas.set_width(dims.width);
        canvas.set_height(dims.height);
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            ..Default::default()
        });
        let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas))?;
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

        let mut paint = PaintGpu::new_sized(&device, dims.width, dims.height);
        let workbench = Workbench::default();
        paint.lighting = workbench.lighting;
        paint.neural_gloss = true;
        let screen = Screen::new(surface, &adapter, &device, &mut paint);
        let mut commands = vec![Command::Initialize];
        for (slot, pigment) in PIGMENTS.iter().enumerate() {
            commands.push(Command::EquipRack(slot, pigment.recipe));
        }
        let mut painter = Self {
            device,
            queue,
            screen,
            paint,
            commands,
            stroke: None,
            brush: Brush::Round,
            workbench,
            undo_depth: 0,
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
                serde_json::json!({"slot": slot, "name": pigment.name, "rgb": pigment.rgb})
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

    /// How full the brush is, from 0 to 1.
    pub fn load(&self) -> f32 {
        self.workbench.session.loads[self.brush.index()]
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
        let load = &mut self.workbench.session.loads[self.brush.index()];
        *load = (*load + 0.25).min(1.);
        self.commands.push(Command::ServiceMaterial(
            self.brush,
            BrushService::DipRack(slot),
            material,
        ));
    }

    pub fn clean_brush(&mut self) {
        self.end();
        self.snapshot();
        self.workbench.session.loads[self.brush.index()] = 0.;
        self.commands
            .push(Command::Service(self.brush, BrushService::Wipe(0.)));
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

    pub fn undo(&mut self) {
        self.end();
        if self.undo_depth > 0 && self.workbench.undo() {
            self.undo_depth -= 1;
            self.commands.push(Command::Undo);
        }
    }

    /// Starts a stroke. `at` is the time of the input, on the page's clock.
    pub fn begin(&mut self, pen: bool, x: f32, y: f32, pressure: f32, at: f64) {
        self.end();
        self.snapshot();
        self.input_at.get_or_insert(at);
        self.use_paint(1, pressure);
        self.stroke = Some(Stroke::start_full_dims(
            if pen { Source::Pen } else { Source::Mouse },
            sample(x, y, pressure, at),
            self.size(),
            Surface::Canvas,
            self.brush,
            self.workbench.angle.to_radians(),
            true,
            self.load(),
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
        stroke.extend(sample(x, y, pressure, at), &mut self.commands);
        self.use_paint(self.commands.len() - before, pressure);
    }

    pub fn end(&mut self) {
        if let Some(stroke) = self.stroke.take() {
            stroke.finish(&mut self.commands);
        }
    }

    /// Paints what arrived since the last frame. Call it once per animation frame. Input
    /// waits here while the graphics card is behind. Returns whether it drew anything.
    pub fn frame(&mut self) -> Result<bool, JsError> {
        if self.commands.is_empty() || locked(&self.timings).waiting >= MOST_WAITING {
            return Ok(false);
        }
        let started = now();
        let commands = std::mem::take(&mut self.commands);
        let mut steps = commands.chunks(MAX_COMMANDS).peekable();
        while let Some(step) = steps.next() {
            let mut encoder = self.device.create_command_encoder(&Default::default());
            self.paint
                .encode(&self.device, &self.queue, &mut encoder, step);
            let mut fence = None;
            if steps.peek().is_none() {
                self.screen
                    .draw(&mut encoder)
                    .map_err(|error| JsError::new(&error))?;
                fence = Some(self.copy_fence(&mut encoder));
            }
            self.queue.submit([encoder.finish()]);
            if let Some(fence) = fence {
                self.watch(fence, started);
            }
        }
        Ok(true)
    }

    /// Fills the canvas and the brush as the desktop's `--benchmark` does.
    pub fn seed_benchmark(&mut self) {
        self.end();
        self.set_size(64.);
        self.commands.extend([
            Command::SeedBenchmark,
            Command::Service(self.brush, BrushService::Load(0)),
        ]);
    }

    pub fn is_idle(&self) -> bool {
        self.commands.is_empty() && locked(&self.timings).waiting == 0
    }

    /// Three numbers for each finished frame, in milliseconds: encoding, submitting until the
    /// paint is finished, and oldest input until the paint is finished (-1 without input).
    pub fn take_timings(&self) -> Vec<f64> {
        std::mem::take(&mut locked(&self.timings).frames)
    }

    pub fn take_errors(&self) -> Vec<String> {
        std::mem::take(&mut locked(&self.errors))
    }

    /// The painting as RGBA bytes. Checks compare them with the desktop's.
    pub fn pixels(&self) -> js_sys::Promise {
        let dims = self.paint.dims;
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let buffer = self.paint.readback(&self.device, &mut encoder);
        self.queue.submit([encoder.finish()]);
        js_sys::Promise::new(&mut |resolve, reject| {
            let copy = buffer.clone();
            buffer
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = match result {
                        Ok(()) => {
                            let rgba =
                                crate::gpu::unpad_rgba(&copy.slice(..).get_mapped_range(), dims);
                            resolve.call1(
                                &JsValue::NULL,
                                &js_sys::Uint8Array::from(rgba.as_slice()).into(),
                            )
                        }
                        Err(error) => reject.call1(&JsValue::NULL, &error.to_string().into()),
                    };
                });
        })
    }
}

impl Painter {
    fn snapshot(&mut self) {
        let limit = self.paint.dims.max_history();
        if self.undo_depth == limit {
            self.workbench.history.pop_front();
        }
        self.undo_depth = (self.undo_depth + 1).min(limit);
        self.workbench.snapshot();
        self.commands.push(Command::Snapshot);
    }

    /// The load meter runs down with each contact, as on the desktop.
    fn use_paint(&mut self, contacts: usize, pressure: f32) {
        let size = (self.size() / 64.).clamp(0.4, 2.);
        let used = (0.0008 * size * pressure).min(0.002) * contacts as f32;
        let load = &mut self.workbench.session.loads[self.brush.index()];
        *load = (*load - used).max(0.);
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
