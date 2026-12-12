use crate::gpu::{self, CanvasDims, PaintGpu};
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use std::{
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
};

const TEMPLATE: &str = include_str!("../artifacts/after-the-rain/viewer/template.html");
const BUNDLE: &str = include_str!("../artifacts/after-the-rain/viewer/bundle.js");

#[derive(Serialize)]
pub struct View {
    title: String,
    width: u32,
    height: u32,
    tilt: [f32; 2],
    lighting: bool,
    reflection_only: bool,
    light_direction: [f32; 3],
    sheen: f32,
}

impl View {
    pub fn new(path: &Path, paint: &PaintGpu) -> Self {
        let [x, y, z] = paint.lighting.light_direction();
        Self {
            title: path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("Painting")
                .into(),
            width: paint.dims.width,
            height: paint.dims.height,
            tilt: [paint.canvas_tilt.x, paint.canvas_tilt.y],
            lighting: paint.lighting.enabled,
            reflection_only: paint.reflection_only,
            light_direction: [x, -y, z],
            sheen: paint.lighting.specular_sheen,
        }
    }
}

pub fn save_async(
    path: PathBuf,
    view: View,
    buffers: [wgpu::Buffer; 4],
) -> Receiver<Result<PathBuf, String>> {
    let readbacks = buffers.map(PaintGpu::map_bytes_async);
    let (done, result) = mpsc::channel();
    std::thread::spawn(move || {
        let saved = write_html(&path, view, readbacks).map(|()| path);
        let _ = done.send(saved);
    });
    result
}

fn write_html(
    path: &Path,
    view: View,
    readbacks: [Receiver<Result<Vec<u8>, String>>; 4],
) -> Result<(), String> {
    let directory = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
    let mut file = BufWriter::new(temp.as_file_mut());
    let (header, tail) = TEMPLATE
        .split_once("/* DATA */")
        .expect("viewer data marker");
    let (before_bundle, footer) = tail
        .split_once("/* BUNDLE */")
        .expect("viewer bundle marker");
    let dims = CanvasDims {
        width: view.width,
        height: view.height,
    };
    let config = serde_json::to_string(&view)
        .map_err(|e| e.to_string())?
        .replace('<', r"\u003c");
    let io_error = |error: std::io::Error| error.to_string();
    file.write_all(header.as_bytes()).map_err(io_error)?;
    file.write_all(config.trim_end_matches('}').as_bytes())
        .map_err(io_error)?;
    file.write_all(b",\"maps\":{").map_err(io_error)?;
    for (index, (name, readback)) in ["albedo", "normal", "orm", "specular"]
        .into_iter()
        .zip(readbacks)
        .enumerate()
    {
        let data = readback.recv().map_err(|err| err.to_string())??;
        let mut pixels = gpu::unpad_rgba(&data, dims);
        drop(data);
        for rgba in pixels.chunks_exact_mut(4) {
            if name == "orm" {
                rgba.copy_from_slice(&[255, rgba[0], 0, 255]);
            } else if name == "specular" {
                rgba.copy_from_slice(&[255, 255, 255, rgba[0]]);
            }
        }
        let mut png_bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut png_bytes, dims.width, dims.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        if name == "albedo" {
            encoder.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
        }
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(&pixels)
            .map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
        if index != 0 {
            file.write_all(b",").map_err(io_error)?;
        }
        write!(file, "\"{name}\":\"data:image/png;base64,").map_err(io_error)?;
        let mut encoded = base64::write::EncoderWriter::new(&mut file, &STANDARD);
        encoded.write_all(&png_bytes).map_err(io_error)?;
        encoded.finish().map_err(io_error)?;
        drop(encoded);
        file.write_all(b"\"").map_err(io_error)?;
    }
    file.write_all(b"}}").map_err(io_error)?;
    file.write_all(before_bundle.as_bytes()).map_err(io_error)?;
    file.write_all(BUNDLE.as_bytes()).map_err(io_error)?;
    file.write_all(footer.as_bytes()).map_err(io_error)?;
    file.flush().map_err(io_error)?;
    drop(file);
    temp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
