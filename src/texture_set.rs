//! Engine-ready PBR texture sets exported from the painted canvas.
//!
//! The GPU renders a few full-precision master maps (albedo, normal, height, roughness and
//! specular). An engine profile then only reorders channels on the CPU, so a new target
//! costs no extra GPU work. Every file is a 16-bit PNG except the baked preview.
use crate::gpu::{self, CanvasDims, ExportKind, PaintGpu, PngChannels};
use serde_json::{json, Value};
use std::path::Path;

/// Stored height is `(h + HEIGHT_OFFSET) / HEIGHT_RANGE`, matching the shader's height export.
const HEIGHT_OFFSET: f32 = 0.15;
const HEIGHT_RANGE: f32 = 1.15;
/// The normal map treats one height unit as this many pixels of rise per pixel of run.
const PIXELS_PER_HEIGHT_UNIT: f32 = 3.5;
/// Roughness the exports report for bare primed ground.
const GROUND_ROUGHNESS: f32 = 0.85;
const FULL: u16 = u16::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Profile {
    Unreal,
    Godot,
    ThreeJs,
    Blender,
    UnityUrp,
    UnityHdrp,
}

/// How a profile stores roughness, ambient occlusion and metallic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Packing {
    /// R occlusion, G roughness, B metallic.
    Orm,
    /// R metallic, A smoothness (one minus roughness).
    UnityMetallicSmoothness,
    /// R metallic, G occlusion, B detail mask, A smoothness.
    UnityMask,
    /// Roughness stays a plain grayscale image.
    Separate,
}

impl Profile {
    pub const ALL: [Profile; 6] = [
        Profile::Unreal,
        Profile::Godot,
        Profile::ThreeJs,
        Profile::Blender,
        Profile::UnityUrp,
        Profile::UnityHdrp,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Unreal => "unreal",
            Self::Godot => "godot",
            Self::ThreeJs => "threejs",
            Self::Blender => "blender",
            Self::UnityUrp => "unity-urp",
            Self::UnityHdrp => "unity-hdrp",
        }
    }

    pub fn parse(name: &str) -> Result<Self, String> {
        match name.trim().to_ascii_lowercase().as_str() {
            "unreal" => Ok(Self::Unreal),
            "godot" => Ok(Self::Godot),
            "threejs" | "three" | "gltf" => Ok(Self::ThreeJs),
            "blender" => Ok(Self::Blender),
            "unity-urp" | "unity" => Ok(Self::UnityUrp),
            "unity-hdrp" => Ok(Self::UnityHdrp),
            other => Err(format!(
                "Unknown profile '{other}'. Expected {}.",
                Self::ALL.map(Self::name).join(", ")
            )),
        }
    }

    /// Unreal expects DirectX (Y down) normal maps; the other targets use OpenGL (Y up).
    pub fn normal_is_directx(self) -> bool {
        self == Self::Unreal
    }

    fn packing(self) -> Packing {
        match self {
            Self::Unreal | Self::Godot | Self::ThreeJs => Packing::Orm,
            Self::UnityUrp => Packing::UnityMetallicSmoothness,
            Self::UnityHdrp => Packing::UnityMask,
            Self::Blender => Packing::Separate,
        }
    }

    fn notes(self) -> &'static [&'static str] {
        match self {
            Self::Unreal => &[
                "Import the normal map with Normal Map compression; this set uses the DirectX (Y down) convention Unreal expects.",
                "Import the ORM texture with sRGB off. R is ambient occlusion, G is roughness and B is metallic.",
                "Import the height map as 16-bit grayscale with sRGB off for displacement or parallax.",
            ],
            Self::Godot => &[
                "Godot reads OpenGL (Y up) normal maps. Set the import type to Normal Map.",
                "Use an ORMMaterial3D: it reads occlusion, roughness and metallic from the R, G and B channels of the ORM texture.",
                "Import the albedo as sRGB and every other map as linear data.",
            ],
            Self::ThreeJs => &[
                "Assign the ORM texture to aoMap (R), roughnessMap (G) and metalnessMap (B).",
                "Set colorSpace to SRGBColorSpace on the albedo only. Leave the other maps as NoColorSpace.",
                "The normal map uses the OpenGL convention. For displacementMap, use the height range in the manifest to choose displacementScale and displacementBias.",
                "Browsers decode 16-bit PNG to 8 bits, so three.js receives 8-bit precision.",
            ],
            Self::Blender => &[
                "Load the albedo as sRGB and every other image as Non-Color.",
                "Connect the normal map through a Normal Map node (OpenGL, Y up) and the height map through a Displacement node.",
                "Connect roughness to Roughness and specular to Specular IOR Level.",
            ],
            Self::UnityUrp => &[
                "Use the metallic-smoothness texture as the Metallic Map with sRGB off. R is metallic and alpha is smoothness (one minus roughness).",
                "Import the normal map as Texture Type Normal map. This set uses the OpenGL (Y up) convention.",
                "Unity may import 16-bit PNG as 8-bit, so check the import preview for the height map.",
            ],
            Self::UnityHdrp => &[
                "Use the mask texture as the Mask Map with sRGB off. R is metallic, G is ambient occlusion, B is the detail mask and alpha is smoothness (one minus roughness).",
                "Import the normal map as Texture Type Normal map. This set uses the OpenGL (Y up) convention.",
                "Unity may import 16-bit PNG as 8-bit, so check the import preview for the height map.",
            ],
        }
    }
}

/// Options for one texture-set export.
#[derive(Clone, Debug)]
pub struct TextureSetOptions {
    pub profile: Profile,
    /// File name stem. Letters, digits, `-` and `_` only. Defaults to `texture`.
    pub name: Option<String>,
    /// Use coverage alpha and paint-only color in the albedo, for decals and sprites.
    pub alpha: bool,
    /// Smooth the deposit tooth grid in the height and normal maps.
    pub smooth_height: bool,
}

fn file_stem(name: Option<&str>) -> Result<String, String> {
    let stem = name.unwrap_or("texture").trim();
    if stem.is_empty()
        || !stem
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("Texture set name may contain only letters, digits, '-' and '_'.".to_string());
    }
    Ok(stem.to_string())
}

/// Occlusion, roughness and metallic in R, G and B. Paint has no metal and no baked
/// occlusion, so those channels are 0 and fully white.
pub fn pack_orm(roughness: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(roughness.len());
    for texel in roughness.chunks_exact(4) {
        out.extend_from_slice(&[FULL, texel[0], 0, FULL]);
    }
    out
}

/// Metallic in RGB and smoothness (one minus roughness) in alpha.
pub fn pack_unity_metallic_smoothness(roughness: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(roughness.len());
    for texel in roughness.chunks_exact(4) {
        out.extend_from_slice(&[0, 0, 0, FULL - texel[0]]);
    }
    out
}

/// HDRP mask: metallic, occlusion, detail mask and smoothness.
pub fn pack_unity_mask(roughness: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(roughness.len());
    for texel in roughness.chunks_exact(4) {
        out.extend_from_slice(&[0, FULL, 0, FULL - texel[0]]);
    }
    out
}

fn mean_where_painted(specular: &[u16]) -> f32 {
    let painted: Vec<f32> = specular
        .chunks_exact(4)
        .map(|texel| f32::from(texel[0]) / 65535.0)
        .filter(|value| *value > 0.01)
        .collect();
    if painted.is_empty() {
        0.0
    } else {
        painted.iter().sum::<f32>() / painted.len() as f32
    }
}

/// Rounds to four decimals so manifests do not show f32 conversion noise.
fn round4(value: f32) -> f64 {
    (f64::from(value) * 10_000.0).round() / 10_000.0
}

struct Written {
    role: &'static str,
    file: String,
    channels: &'static str,
    color_space: &'static str,
}

/// Writes a texture set for `profile` and returns its manifest.
///
/// The session's lighting, tiling and neural gloss describe the look. Export settings that
/// this function changes are restored before it returns.
pub fn export_texture_set(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    paint: &mut PaintGpu,
    out_dir: &Path,
    options: &TextureSetOptions,
) -> Result<Value, String> {
    let stem = file_stem(options.name.as_deref())?;
    std::fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let saved = (
        paint.smooth_height,
        paint.gl_normals,
        paint.export_bits,
        paint.lighting.enabled,
    );
    let result = render_set(device, queue, paint, out_dir, options, &stem);
    (
        paint.smooth_height,
        paint.gl_normals,
        paint.export_bits,
        paint.lighting.enabled,
    ) = saved;
    result
}

fn render_set(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    paint: &mut PaintGpu,
    out_dir: &Path,
    options: &TextureSetOptions,
    stem: &str,
) -> Result<Value, String> {
    let profile = options.profile;
    let dims: CanvasDims = paint.dims;
    let lighting = paint.lighting;
    let neural_gloss = paint.neural_gloss;
    let tileable = paint.tile;
    paint.smooth_height = options.smooth_height;
    paint.gl_normals = !profile.normal_is_directx();

    let mut files: Vec<Written> = Vec::new();
    let mut write = |role: &'static str,
                     suffix: &str,
                     samples: &[u16],
                     channels: PngChannels,
                     color_space: &'static str|
     -> Result<(), String> {
        let file = format!("{stem}_{suffix}.png");
        gpu::write_png16_channels(
            &out_dir.join(&file),
            samples,
            dims,
            channels,
            color_space == "srgb",
        )?;
        files.push(Written {
            role,
            file,
            channels: match channels {
                PngChannels::Gray => "R",
                PngChannels::Rgb => "RGB",
                PngChannels::Rgba => "RGBA",
            },
            color_space,
        });
        Ok(())
    };

    // Albedo: with alpha it is the paint-only color; the transparent pass honors lighting,
    // so switch it off for that read.
    let albedo = if options.alpha {
        paint.lighting.enabled = false;
        let transparent = paint.readback_rgba16(device, queue, ExportKind::Transparent);
        paint.lighting.enabled = lighting.enabled;
        transparent?
    } else {
        paint.readback_rgba16(device, queue, ExportKind::Albedo)?
    };
    write(
        "albedo",
        "albedo",
        &albedo,
        if options.alpha {
            PngChannels::Rgba
        } else {
            PngChannels::Rgb
        },
        "srgb",
    )?;
    let normal = paint.readback_rgba16(device, queue, ExportKind::Normal)?;
    write("normal", "normal", &normal, PngChannels::Rgb, "linear")?;
    let height = paint.readback_rgba16(device, queue, ExportKind::Height)?;
    write("height", "height", &height, PngChannels::Gray, "linear")?;
    let specular = paint.readback_rgba16(device, queue, ExportKind::Specular)?;
    write(
        "specular",
        "specular",
        &specular,
        PngChannels::Gray,
        "linear",
    )?;

    let roughness = paint.readback_rgba16(device, queue, ExportKind::Roughness)?;
    let packed_note = match profile.packing() {
        Packing::Orm => {
            write(
                "orm",
                "orm",
                &pack_orm(&roughness),
                PngChannels::Rgb,
                "linear",
            )?;
            "R = ambient occlusion (white), G = roughness, B = metallic (0)"
        }
        Packing::UnityMetallicSmoothness => {
            write(
                "metallic_smoothness",
                "metallic_smoothness",
                &pack_unity_metallic_smoothness(&roughness),
                PngChannels::Rgba,
                "linear",
            )?;
            "R = metallic (0), A = smoothness (1 - roughness)"
        }
        Packing::UnityMask => {
            write(
                "mask",
                "mask",
                &pack_unity_mask(&roughness),
                PngChannels::Rgba,
                "linear",
            )?;
            "R = metallic (0), G = ambient occlusion (white), B = detail mask (0), A = smoothness (1 - roughness)"
        }
        Packing::Separate => {
            write(
                "roughness",
                "roughness",
                &roughness,
                PngChannels::Gray,
                "linear",
            )?;
            "roughness is a plain grayscale image; metallic is 0 and occlusion is white"
        }
    };

    // Baked preview: the lit render at 8 bits, for checking the look in a viewer.
    paint.export_bits = 8;
    let preview = format!("{stem}_preview.png");
    paint.export_png(device, queue, ExportKind::Color, &out_dir.join(&preview))?;

    let file_list: Vec<Value> = files
        .iter()
        .map(|w| {
            json!({
                "role": w.role,
                "file": w.file,
                "channels": w.channels,
                "color_space": w.color_space,
                "bit_depth": 16,
            })
        })
        .collect();
    let manifest = json!({
        "format": "pigment-studio-texture-set-v1",
        "name": stem,
        "profile": profile.name(),
        "size": [dims.width, dims.height],
        "tileable": tileable,
        "files": file_list,
        "preview": {
            "file": preview,
            "bit_depth": 8,
            "color_space": "srgb",
            "note": "Lit render with the session's studio light and reflections; one light and tilt only.",
        },
        "albedo": {
            "alpha": options.alpha,
            "note": if options.alpha {
                "RGB is paint-only color and alpha is paint coverage. The ground is not included."
            } else {
                "Unlit paint color over the ground, fully opaque."
            },
        },
        "normal": {
            "convention": if profile.normal_is_directx() { "directx" } else { "opengl" },
            "tangent_space": true,
            "smooth_height": options.smooth_height,
        },
        "height": {
            "channel": "R",
            "encoding": "stored = (h + 0.15) / 1.15",
            "offset": round4(HEIGHT_OFFSET),
            "range": round4(HEIGHT_RANGE),
            "flat_ground_value": round4(HEIGHT_OFFSET / HEIGHT_RANGE),
            "pixels_per_height_unit": round4(PIXELS_PER_HEIGHT_UNIT),
            "full_range_pixels": round4(HEIGHT_RANGE * PIXELS_PER_HEIGHT_UNIT),
            "impasto_depth": round4(lighting.impasto_depth),
            "canvas_weave": round4(lighting.canvas_weave),
        },
        "material": {
            "packing": packed_note,
            "roughness": "perceptual roughness, linear, 0 to 1",
            "ground_roughness": round4(GROUND_ROUGHNESS),
            "metallic": 0.0,
            "specular": {
                "encoding": "reflection strength times paint coverage, linear, 0 to 1; bare ground is 0",
                "mean_over_painted": round4(mean_where_painted(&specular)),
                "specular_sheen_gain": round4(lighting.specular_sheen),
            },
            "neural_gloss": neural_gloss,
        },
        "import_notes": profile
            .notes()
            .iter()
            .chain(std::iter::once(
                &"Some importers reduce 16-bit PNG to 8 bits. Check the import preview where precision matters.",
            ))
            .collect::<Vec<_>>(),
    });
    let manifest_path = out_dir.join(format!("{stem}_manifest.json"));
    std::fs::write(
        &manifest_path,
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let mut manifest = manifest;
    manifest["manifest"] = json!(manifest_path.display().to_string());
    Ok(manifest)
}
