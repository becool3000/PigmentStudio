use std::collections::HashSet;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;

use serde::Deserialize;

use crate::gpu::{self, CanvasDims, ExportKind, PaintGpu};
use crate::recording::{replay_on_gpu, resolve_path, RecordedEvent, Recording, SurfaceKind};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Comparison {
    format: String,
    base: String,
    regions: Vec<Region>,
    candidates: Vec<Candidate>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Region {
    name: String,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Candidate {
    name: String,
    events: Vec<RecordedEvent>,
}

pub fn run(manifest_path: &Path, output: &Path) -> Result<(), String> {
    let text = fs::read_to_string(manifest_path)
        .map_err(|err| format!("{}: {err}", manifest_path.display()))?;
    let comparison: Comparison = serde_json::from_str(&text).map_err(|err| err.to_string())?;
    comparison.validate()?;

    let base_path = resolve_path(manifest_path.parent(), &comparison.base);
    let text = crate::recording::read_text(&base_path)
        .map_err(|err| format!("{}: {err}", base_path.display()))?;
    let mut recording = Recording::parse(&text)?;

    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN | wgpu::Backends::METAL,
        ..Default::default()
    });
    let (device, queue, _) = pollster::block_on(gpu::device(&instance, None))?;
    let mut paint = PaintGpu::new(&device);
    replay_on_gpu(
        &device,
        &queue,
        &mut paint,
        &recording,
        base_path.parent(),
        None,
    )?;
    for region in &comparison.regions {
        region.validate_bounds(paint.dims)?;
    }

    // A new directory prevents an export from overwriting an input or any previous result.
    fs::create_dir(output).map_err(|err| format!("{}: {err}", output.display()))?;
    let base_pixels = paint.readback_rgba_bytes(&device, &queue, ExportKind::Color)?;
    for region in &comparison.regions {
        region.write_crop(
            &base_pixels,
            paint.dims,
            &output.join(format!("{}--before.png", region.name)),
        )?;
    }

    let base_len = recording.events.len();
    for candidate in comparison.candidates {
        recording.events.extend(candidate.events);
        replay_on_gpu(
            &device,
            &queue,
            &mut paint,
            &recording,
            base_path.parent(),
            None,
        )
        .map_err(|err| format!("Candidate '{}': {err}", candidate.name))?;
        recording.events.truncate(base_len);

        let pixels = paint.readback_rgba_bytes(&device, &queue, ExportKind::Color)?;
        for region in &comparison.regions {
            region.write_crop(
                &pixels,
                paint.dims,
                &output.join(format!("{}--after-{}.png", region.name, candidate.name)),
            )?;
        }
    }
    Ok(())
}

impl Comparison {
    fn validate(&self) -> Result<(), String> {
        if self.format != "pigment-studio-brush-comparison-v1" {
            return Err(format!("Unknown comparison format '{}'.", self.format));
        }
        validate_names(
            self.regions.iter().map(|region| region.name.as_str()),
            "region",
        )?;
        validate_names(
            self.candidates
                .iter()
                .map(|candidate| candidate.name.as_str()),
            "candidate",
        )?;
        for candidate in &self.candidates {
            for event in &candidate.events {
                match event {
                    RecordedEvent::Stroke {
                        surface: SurfaceKind::Canvas,
                        ink: false,
                        charcoal: false,
                        erase: false,
                        samples,
                        ..
                    } if !samples.is_empty() => {}
                    RecordedEvent::SetMix { .. }
                    | RecordedEvent::Service { .. }
                    | RecordedEvent::AutoFlow { .. } => {}
                    _ => {
                        return Err(format!(
                            "Candidate '{}' must use oil canvas strokes or brush setup events.",
                            candidate.name
                        ))
                    }
                }
            }
        }
        Ok(())
    }
}

fn validate_names<'a>(names: impl Iterator<Item = &'a str>, kind: &str) -> Result<(), String> {
    let mut seen = HashSet::new();
    for name in names {
        if name.is_empty()
            || name.len() > 48
            || !name.split('-').all(|word| {
                !word.is_empty()
                    && word
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
        {
            return Err(format!("Invalid {kind} name '{name}'. Use 1–48 lowercase ASCII letters or digits, with single hyphens between words."));
        }
        if !seen.insert(name) {
            return Err(format!("Duplicate {kind} name '{name}'."));
        }
    }
    if seen.is_empty() {
        return Err(format!("Provide at least one {kind}."));
    }
    Ok(())
}

impl Region {
    fn validate_bounds(&self, dims: CanvasDims) -> Result<(), String> {
        if self.width == 0
            || self.height == 0
            || self.x.saturating_add(self.width) > dims.width
            || self.y.saturating_add(self.height) > dims.height
        {
            return Err(format!(
                "Region '{}' is empty or outside the {}×{} canvas.",
                self.name, dims.width, dims.height
            ));
        }
        Ok(())
    }

    fn write_crop(&self, canvas: &[u8], dims: CanvasDims, path: &Path) -> Result<(), String> {
        let write = || -> Result<(), Box<dyn std::error::Error>> {
            let file = BufWriter::new(File::create_new(path)?);
            let mut encoder = png::Encoder::new(file, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
            let mut writer = encoder.write_header()?;
            let row_bytes = self.width as usize * 4;
            let stride = dims.width as usize * 4;
            let mut crop = Vec::with_capacity(row_bytes * self.height as usize);
            for y in self.y..self.y + self.height {
                let start = y as usize * stride + self.x as usize * 4;
                crop.extend_from_slice(&canvas[start..start + row_bytes]);
            }
            writer.write_image_data(&crop)?;
            writer.finish()?;
            Ok(())
        };
        write().map_err(|err| format!("{}: {err}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dx12_comparison_restores_wet_base_between_candidates() {
        let temp = tempfile::tempdir().unwrap();
        let base_path = temp.path().join("wet-board.json");
        let base = include_str!("../demos/brush-comparison/wet-board.json");
        fs::write(&base_path, base).unwrap();
        let mut manifest: serde_json::Value =
            serde_json::from_str(include_str!("../demos/brush-comparison/compare.json")).unwrap();
        let candidates = manifest["candidates"].as_array_mut().unwrap();
        let mut repeated = candidates[0].clone();
        repeated["name"] = "repeat-mop".into();
        candidates.push(repeated);
        candidates.push(serde_json::json!({"name": "control", "events": []}));
        let manifest_path = temp.path().join("compare.json");
        fs::write(&manifest_path, manifest.to_string()).unwrap();
        let out = temp.path().join("result");

        run(&manifest_path, &out).unwrap();
        let read = |file: &str| fs::read(out.join(file)).unwrap();
        for region in ["soft-transition", "hard-edge", "curved-stroke"] {
            let before = read(&format!("{region}--before.png"));
            let mop = read(&format!("{region}--after-clean-soft-mop.png"));
            let filbert = read(&format!("{region}--after-light-filbert.png"));
            assert_eq!(before, read(&format!("{region}--after-control.png")));
            assert_eq!(mop, read(&format!("{region}--after-repeat-mop.png")));
            assert_ne!(before, mop, "{region}: clean mop should move wet paint");
            assert_ne!(before, filbert, "{region}: filbert should lay down paint");
            let header = png::Decoder::new(&before[..]).read_info().unwrap();
            assert_eq!(header.info().size(), (144, 168));
        }
        assert_eq!(fs::read_to_string(base_path).unwrap(), base);
    }
}
