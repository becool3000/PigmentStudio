//! Pinned notes and diagnostic inspection system for agent-human collaboration.
//! Notes are stored in `notes.json` in the workspace root.
//! When a note is pinned, it can automatically capture GPU layer diagnostics at that point.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{fs, io::Write, sync::mpsc};

pub const DEFAULT_NOTES_FILE: &str = "notes.json";
const CAPTURE_ROOT: &str = "note-captures";
static NOTES_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Note {
    pub id: u32,
    pub x: f32, // Canvas x coordinate in native canvas pixels
    pub y: f32, // Canvas y coordinate in native canvas pixels
    pub text: String,
    pub author: String,
    pub created_at: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<GpuDiagnostics>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture: Option<NoteCapture>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NoteCapture {
    pub version: u32,
    pub app_version: String,
    pub gpu: String,
    pub gpu_driver: String,
    pub project_name: Option<String>,
    pub canvas_size: [u32; 2],
    pub canvas_tilt_deg: [f32; 2],
    pub pin_window_px: Option<[f32; 2]>,
    pub lighting: crate::recording::LightingConfig,
    pub neural_gloss: bool,
    #[serde(default)]
    pub reflection_only: bool,
    pub seamless_tiling: bool,
    pub layers: crate::project::LayersMeta,
    pub tool: String,
    pub brush_size_px: f32,
    pub gravity: crate::GravitySettings,
    pub zoom: f32,
    pub display_scale: f32,
    pub recording_event_count: usize,
    pub screenshot: Option<Screenshot>,
    pub screenshot_error: Option<String>,
    pub diagnostics_error: Option<String>,
    pub evidence_folder: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Screenshot {
    pub file: String,
    pub size: [u32; 2],
    pub viewport_origin: [u32; 2],
}

pub struct ScreenshotReadback {
    pub buffer: wgpu::Buffer,
    pub origin: [u32; 2],
    pub dims: crate::gpu::CanvasDims,
    pub bgra: bool,
}

pub fn encode_screenshot(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    texture: &wgpu::Texture,
    viewport: egui::Rect,
) -> Result<ScreenshotReadback, String> {
    use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb, Rgba8Unorm, Rgba8UnormSrgb};
    if !texture.usage().contains(wgpu::TextureUsages::COPY_SRC) {
        return Err("The display surface does not support screenshots.".into());
    }
    let bgra = match texture.format() {
        Bgra8Unorm | Bgra8UnormSrgb => true,
        Rgba8Unorm | Rgba8UnormSrgb => false,
        _ => return Err("The display format does not support PNG capture.".into()),
    };
    let x = (viewport.left().ceil().max(0.) as u32).min(texture.width());
    let y = (viewport.top().ceil().max(0.) as u32).min(texture.height());
    let right = (viewport.right().floor().max(0.) as u32).min(texture.width());
    let bottom = (viewport.bottom().floor().max(0.) as u32).min(texture.height());
    if right <= x || bottom <= y {
        return Err("The canvas viewport is outside the window.".into());
    }
    let dims = crate::gpu::CanvasDims {
        width: right - x,
        height: bottom - y,
    };
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Note screenshot readback"),
        size: dims.readback_bytes(),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x, y, z: 0 },
            ..texture.as_image_copy()
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(dims.readback_padded_row()),
                rows_per_image: Some(dims.height),
            },
        },
        wgpu::Extent3d {
            width: dims.width,
            height: dims.height,
            depth_or_array_layers: 1,
        },
    );
    Ok(ScreenshotReadback {
        buffer,
        origin: [x, y],
        dims,
        bgra,
    })
}

pub fn save_capture(
    path: PathBuf,
    point: egui::Pos2,
    text: String,
    mut capture: NoteCapture,
    diagnostics: wgpu::Buffer,
    screenshot: Result<ScreenshotReadback, String>,
) -> mpsc::Receiver<Result<Note, String>> {
    fn map(buffer: &wgpu::Buffer) -> mpsc::Receiver<Result<(), wgpu::BufferAsyncError>> {
        let (tx, rx) = mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        rx
    }
    let diagnostic_ready = map(&diagnostics);
    let screenshot = screenshot.map(|readback| {
        let ready = map(&readback.buffer);
        (readback, ready)
    });
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| -> Result<Note, String> {
            let diagnostics = match diagnostic_ready
                .recv()
                .map_err(|err| err.to_string())
                .and_then(|result| result.map_err(|err| err.to_string()))
            {
                Ok(()) => Some(crate::gpu::PaintGpu::decode_diagnostics(
                    &diagnostics.slice(..).get_mapped_range(),
                )),
                Err(error) => {
                    capture.diagnostics_error = Some(error);
                    None
                }
            };
            let folder_root = path.with_file_name(CAPTURE_ROOT);
            fs::create_dir_all(&folder_root).map_err(|err| err.to_string())?;
            let folder = tempfile::Builder::new()
                .prefix("note-")
                .tempdir_in(&folder_root)
                .map_err(|err| err.to_string())?;
            let image = screenshot.and_then(|(shot, ready)| {
                ready
                    .recv()
                    .map_err(|err| err.to_string())?
                    .map_err(|err| err.to_string())?;
                let mut pixels =
                    crate::gpu::unpad_rgba(&shot.buffer.slice(..).get_mapped_range(), shot.dims);
                for pixel in pixels.chunks_exact_mut(4) {
                    if shot.bgra {
                        pixel.swap(0, 2);
                    }
                    pixel[3] = 255;
                }
                let file = "canvas.png".to_string();
                crate::gpu::write_png_sized(&folder.path().join(&file), &pixels, shot.dims, true)?;
                Ok(Screenshot {
                    file,
                    size: [shot.dims.width, shot.dims.height],
                    viewport_origin: shot.origin,
                })
            });
            match image {
                Ok(image) => capture.screenshot = Some(image),
                Err(error) => capture.screenshot_error = Some(error),
            }
            let name = folder.path().file_name().unwrap().to_string_lossy();
            capture.evidence_folder = Some(format!("{CAPTURE_ROOT}/{name}"));
            let note = insert(
                &path,
                point.x,
                point.y,
                &text,
                "artist",
                diagnostics,
                Some((capture, folder.path())),
            )
            .map_err(|err| err.to_string())?;
            let _ = folder.keep();
            Ok(note)
        })();
        let _ = tx.send(result);
    });
    rx
}

pub fn evidence_folder(note: &Note) -> Option<PathBuf> {
    let folder = Path::new(note.capture.as_ref()?.evidence_folder.as_deref()?);
    if folder.parent()? != Path::new(CAPTURE_ROOT) || !folder.is_dir() {
        return None;
    }
    std::path::absolute(folder).ok()
}

pub fn clipboard_text(note: &Note) -> Result<String, serde_json::Error> {
    let mut report = serde_json::to_string_pretty(note)?;
    if let (Some(folder), Some(screenshot)) = (
        evidence_folder(note),
        note.capture
            .as_ref()
            .and_then(|capture| capture.screenshot.as_ref()),
    ) {
        let file = Path::new(&screenshot.file);
        if file == Path::new("canvas.png") {
            let path = folder.join(file);
            report.push_str(&format!("\n\nLocal canvas screenshot: {}", path.display()));
        }
    }
    Ok(report)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GpuDiagnostics {
    /// Mass-weighted reflection strength and roughness stored in the sampled paint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_sheen: Option<[f32; 2]>,
    #[serde(default)]
    pub wet_sheen: Option<[f32; 2]>,
    #[serde(default)]
    pub dry_sheen: Option<[f32; 2]>,
    #[serde(default)]
    pub brush_sheen: Vec<Option<[f32; 2]>>,
    #[serde(default)]
    pub feed_sheen: Vec<Option<[f32; 2]>>,
    pub wet_channels: [f32; 8],
    pub wet_total: f32,
    pub dry_channels: [f32; 8],
    pub dry_total: f32,
    pub ink: [f32; 2],
    pub display_srgb: [u8; 3],
    pub optical: OpticalDiagnostics,
    pub brush_loads: Vec<[f32; 8]>,
    #[serde(default)]
    pub auto_flow: [bool; 6],
    #[serde(default)]
    pub feed_recipes: [[f32; 8]; 6],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpticalDiagnostics {
    pub r_sub_mean: f32,
    pub r_int_mean: f32,
    #[serde(default)]
    pub wet_layer_hiding_ratio_pct: Option<f32>,
    pub intimate_blend_srgb: [u8; 3],
}

pub fn default_path() -> PathBuf {
    PathBuf::from(DEFAULT_NOTES_FILE)
}

pub fn read(path: &Path) -> Vec<Note> {
    fs::read_to_string(path)
        .ok()
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_default()
}

pub fn write(path: &Path, notes: &[Note]) -> Result<(), std::io::Error> {
    let json = serde_json::to_string_pretty(notes).map_err(std::io::Error::other)?;
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(json.as_bytes())?;
    file.persist(path)?;
    Ok(())
}

#[cfg(test)]
pub fn add(
    path: &Path,
    x: f32,
    y: f32,
    text: &str,
    author: &str,
    diagnostics: Option<GpuDiagnostics>,
) -> Note {
    insert(path, x, y, text, author, diagnostics, None).unwrap()
}

fn insert(
    path: &Path,
    x: f32,
    y: f32,
    text: &str,
    author: &str,
    diagnostics: Option<GpuDiagnostics>,
    evidence: Option<(NoteCapture, &Path)>,
) -> Result<Note, std::io::Error> {
    let _guard = NOTES_WRITE.lock().unwrap();
    let mut notes: Vec<Note> = match fs::read_to_string(path) {
        Ok(content) => serde_json::from_str(&content).map_err(std::io::Error::other)?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(err) => return Err(err),
    };
    let next_id = notes.iter().map(|n| n.id).max().map_or(1, |m| m + 1);
    let now = {
        #[cfg(not(test))]
        {
            let dur = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            format!("{}s", dur.as_secs())
        }
        #[cfg(test)]
        {
            "test_time".to_string()
        }
    };
    let note = Note {
        id: next_id,
        x,
        y,
        text: text.trim().to_string(),
        author: author.to_string(),
        created_at: now,
        done: false,
        diagnostics,
        capture: evidence.as_ref().map(|(capture, _)| capture.clone()),
    };
    if let Some((_, folder)) = evidence {
        let json = serde_json::to_string_pretty(&note).map_err(std::io::Error::other)?;
        fs::write(folder.join("note.json"), json)?;
    }
    notes.push(note.clone());
    write(path, &notes)?;
    Ok(note)
}

pub fn set_done(path: &Path, id: u32, done: bool) -> bool {
    let _guard = NOTES_WRITE.lock().unwrap();
    let mut notes = read(path);
    if let Some(note) = notes.iter_mut().find(|n| n.id == id) {
        note.done = done;
        let _ = write(path, &notes);
        true
    } else {
        false
    }
}

#[allow(dead_code)]
pub fn set_text(path: &Path, id: u32, text: &str) -> bool {
    let _guard = NOTES_WRITE.lock().unwrap();
    let mut notes = read(path);
    if let Some(note) = notes.iter_mut().find(|n| n.id == id) {
        note.text = text.trim().to_string();
        let _ = write(path, &notes);
        true
    } else {
        false
    }
}

pub fn remove(path: &Path, id: u32) -> bool {
    let _guard = NOTES_WRITE.lock().unwrap();
    let mut notes = read(path);
    let before_len = notes.len();
    notes.retain(|n| n.id != id);
    if notes.len() < before_len {
        let _ = write(path, &notes);
        true
    } else {
        false
    }
}

pub fn clear_done(path: &Path) -> usize {
    let _guard = NOTES_WRITE.lock().unwrap();
    let mut notes = read(path);
    let before_len = notes.len();
    notes.retain(|n| !n.done);
    let removed = before_len - notes.len();
    if removed > 0 {
        let _ = write(path, &notes);
    }
    removed
}

pub fn compute_optical_diagnostics(
    wet: [f32; 8],
    dry: [f32; 8],
    substrate_bands: [f32; 31],
) -> OpticalDiagnostics {
    let wet_total: f32 = wet.iter().sum();

    let intimate_blend_srgb = {
        let mut combined = [0.0; 8];
        for i in 0..8 {
            combined[i] = wet[i] + dry[i];
        }
        crate::pigment::rgb(combined)
    };

    let spectrum = crate::pigment::spectrum();
    let mut r_sub_sum = 0.0;
    let mut r_int_sum = 0.0;
    let mut y_black = 0.0;
    let mut y_white = 0.0;
    let diffuse = |r: f32| 0.4 * r / (1.0 - 0.60 * r).max(0.00001);

    for (band_idx, band) in spectrum.iter().enumerate() {
        let k0 = band[0];
        let k1 = band[1];
        let s0 = band[2];
        let s1 = band[3];

        let r_sub = substrate_bands[band_idx];
        r_sub_sum += r_sub;

        let r_int = if wet_total <= 0.00001 {
            r_sub
        } else {
            let k_wet: f32 = (0..8).map(|i| wet[i] * [k0, k1][i / 4][i % 4]).sum();
            let s_wet: f32 = (0..8).map(|i| wet[i] * [s0, s1][i / 4][i % 4]).sum();
            let s_safe = s_wet.max(0.000001);
            let r = k_wet / s_safe;
            let a = 1.0 + r;
            let b = (r * (r + 2.0)).sqrt();
            let r_inf = 1.0 / (a + b);
            let u = (k_wet * (k_wet + 2.0 * s_wet)).sqrt();
            let e2 = (-2.0 * u).exp();

            // The same wet film over ideal black and white, weighted by CIE Y.
            let black = r_inf * (1.0 - e2) / (1.0 - e2 * r_inf * r_inf).max(0.00001);
            let white = (r_inf + e2) / (1.0 + e2 * r_inf);
            y_black += diffuse(black) * band[4][1];
            y_white += diffuse(white) * band[4][1];

            let denom = (1.0 - r_sub * r_inf).max(0.00001);
            let d_val = (r_inf - r_sub) / denom;
            let d_denom = (1.0 - e2 * r_inf * d_val).max(0.00001);
            ((r_inf - e2 * d_val) / d_denom).clamp(0.0, 1.0)
        };
        r_int_sum += r_int;
    }

    let r_sub_mean = r_sub_sum / 31.0;
    let r_int_mean = r_int_sum / 31.0;

    let wet_layer_hiding_ratio_pct =
        (y_white > 0.000001).then(|| (100.0 * y_black / y_white).clamp(0.0, 100.0));

    OpticalDiagnostics {
        r_sub_mean,
        r_int_mean,
        wet_layer_hiding_ratio_pct,
        intimate_blend_srgb,
    }
}
