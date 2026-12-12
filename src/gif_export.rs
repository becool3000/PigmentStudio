use crate::{
    gpu::{self, CanvasDims, PaintGpu},
    CanvasProjection,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
};

pub const FRAME_COUNT: usize = 48;
const FRAME_DELAY_CS: u16 = 20;
const HALF_SWEEP_DEG: f32 = 4.5;

#[derive(Clone, Copy)]
pub struct Options {
    pub move_light: bool,
    pub max_edge: u32,
    pub reflection_only: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            move_light: false,
            max_edge: 480,
            reflection_only: false,
        }
    }
}

pub struct Settings {
    pub source: CanvasDims,
    pub light_angles: Option<[f32; FRAME_COUNT]>,
    pub angles: [egui::Vec2; FRAME_COUNT],
    pub reflection_only: bool,
}

impl Settings {
    pub fn new(paint: &PaintGpu, options: Options) -> Self {
        let dims = paint.dims;
        let longest = dims.width.max(dims.height);
        let edge = longest.min(options.max_edge.clamp(1, 640));
        let scale = |v: u32| ((v * edge + longest / 2) / longest).max(1);
        // Shift the center inward near a tilt limit so the sweep stays smooth.
        let center_limit = egui::Vec2::splat(45.0 - HALF_SWEEP_DEG);
        let center = paint.canvas_tilt.clamp(-center_limit, center_limit);
        let sweep =
            |index: usize| (std::f32::consts::TAU * index as f32 / FRAME_COUNT as f32).cos();
        Self {
            light_angles: options.move_light.then(|| {
                std::array::from_fn(|i| {
                    (paint.lighting.light_angle_deg - 30.0 * sweep(i)).rem_euclid(360.0)
                })
            }),
            source: CanvasDims {
                width: scale(dims.width),
                height: scale(dims.height),
            },
            angles: std::array::from_fn(|index| {
                if options.move_light {
                    paint.canvas_tilt
                } else {
                    center - egui::Vec2::splat(HALF_SWEEP_DEG * sweep(index))
                }
            }),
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
    let center = egui::pos2(size.x * 0.5, size.y * 0.5);
    let rect = egui::Rect::from_center_size(center, size);
    // Fit the widest projected corner across the loop without changing zoom per frame.
    let extent = settings
        .angles
        .iter()
        .filter_map(|&angle| CanvasProjection::tilted(rect, angle))
        .map(|projection| {
            let bounds = projection.bounds();
            ((bounds.max - center).max(center - bounds.min) * 2.0 / size).max_elem()
        })
        .fold(1.0_f32, f32::max);
    let fitted = egui::Rect::from_center_size(center, size * (0.92 / extent));
    let mut frames = Vec::with_capacity(FRAME_COUNT);
    let mut samples = Vec::new();
    let stride = ((dims.width * dims.height) as usize / 4096).max(1);
    for (index, (readback, angle)) in readbacks.into_iter().zip(settings.angles).enumerate() {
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
        indexed.delay = FRAME_DELAY_CS;
        encoder
            .write_frame(&indexed)
            .map_err(|err| err.to_string())?;
    }
    encoder.into_inner().map_err(|err| err.to_string())?;
    temp.persist(path).map_err(|err| err.to_string())?;
    Ok(())
}
