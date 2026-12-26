use crate::gpu::{
    ActiveLayer, Brush, CanvasDims, Layers, AUTO_FLOW_BYTES, BRUSH_BYTES, BRUSH_COUNT,
    PIGMENT_BYTES, SIDE,
};
use crate::recording::{BrushKind, LightingConfig, Recording};
use serde::{Deserialize, Serialize};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"PIGMENT4";
/// A project with glass plates. Their paint follows the painting.
const MAGIC_PLATES: &[u8; 8] = b"PIGMENT5";
const LEGACY_PIGMENT3: &[u8; 8] = b"PIGMENT3";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActiveLayerKind {
    Paint,
    Sketch,
}

impl From<ActiveLayer> for ActiveLayerKind {
    fn from(a: ActiveLayer) -> Self {
        match a {
            ActiveLayer::Paint => Self::Paint,
            ActiveLayer::Sketch => Self::Sketch,
        }
    }
}

impl From<ActiveLayerKind> for ActiveLayer {
    fn from(a: ActiveLayerKind) -> Self {
        match a {
            ActiveLayerKind::Paint => Self::Paint,
            ActiveLayerKind::Sketch => Self::Sketch,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LayersMeta {
    pub active: ActiveLayerKind,
    pub paint_visible: bool,
    pub sketch_visible: bool,
    pub sketch_opacity: f32,
    pub reference_visible: bool,
    pub reference_opacity: f32,
    pub has_reference: bool,
}

impl From<Layers> for LayersMeta {
    fn from(l: Layers) -> Self {
        Self {
            active: l.active.into(),
            paint_visible: l.paint_visible,
            sketch_visible: l.sketch_visible,
            sketch_opacity: l.sketch_opacity,
            reference_visible: l.reference_visible,
            reference_opacity: l.reference_opacity,
            has_reference: l.has_reference,
        }
    }
}

impl From<LayersMeta> for Layers {
    fn from(l: LayersMeta) -> Self {
        Self {
            active: l.active.into(),
            paint_visible: l.paint_visible,
            sketch_visible: l.sketch_visible,
            sketch_opacity: l.sketch_opacity,
            reference_visible: l.reference_visible,
            reference_opacity: l.reference_opacity,
            has_reference: l.has_reference,
        }
    }
}

pub const CURRENT_CALIBRATION_VERSION: u32 = 9;

fn default_calibration_version() -> u32 {
    1
}

fn default_side() -> u32 {
    SIDE
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectMeta {
    #[serde(default = "default_calibration_version")]
    pub calibration_version: u32,
    #[serde(default = "default_side")]
    pub canvas_width: u32,
    #[serde(default = "default_side")]
    pub canvas_height: u32,
    #[serde(deserialize_with = "deserialize_loads")]
    pub loads: [f32; BRUSH_COUNT],
    pub jars: Vec<bool>,
    pub sizes: [f32; 2],
    pub angle: f32,
    pub brush: BrushKind,
    pub ink_selected: bool,
    pub charcoal_erase: bool,
    pub charcoal_size: f32,
    pub lighting: LightingConfig,
    pub layers: LayersMeta,
    pub tile: bool,
    pub recording: Recording,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plates: Option<crate::plates::PlatesMeta>,
}

impl ProjectMeta {
    pub fn brush(&self) -> Brush {
        self.brush.into()
    }
}

fn deserialize_loads<'de, D>(deserializer: D) -> Result<[f32; BRUSH_COUNT], D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum LoadMeters {
        Independent([f32; BRUSH_COUNT]),
        Shared([f32; 2]),
    }

    Ok(match LoadMeters::deserialize(deserializer)? {
        LoadMeters::Independent(loads) => loads,
        LoadMeters::Shared([round, flat]) => {
            let mut loads = [0.0; BRUSH_COUNT];
            loads[Brush::Round.index()] = round;
            loads[Brush::Flat.index()] = flat;
            loads
        }
    })
}

pub(crate) fn reservoir_loads(gpu_bytes: &[u8]) -> [f32; BRUSH_COUNT] {
    let start = gpu_bytes.len().saturating_sub(BRUSH_BYTES as usize);
    Brush::ALL.map(|brush| {
        let lanes = brush.load_lanes();
        let brush_bytes = &gpu_bytes[start + lanes.start as usize * PIGMENT_BYTES
            ..start + lanes.end as usize * PIGMENT_BYTES];
        let mass = brush_bytes
            .chunks_exact(PIGMENT_BYTES)
            .flat_map(|paint| paint[..32].chunks_exact(4))
            .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
            .sum::<f32>();
        (mass / 184_000.0).clamp(0.0, 1.0)
    })
}

/// PackBits-style RLE over 32-bit words:
/// `header > 0`: repeat next `u32` `header` times.
/// `header < 0`: copy next `-header` literal `u32` words.
pub(crate) fn rle_encode_u32(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() / 32);
    rle_write_u32(bytes, &mut out).expect("memory takes every write");
    out
}

/// Writes what [`rle_encode_u32`] returns without holding it in memory.
fn rle_write_u32(bytes: &[u8], out: &mut impl Write) -> io::Result<()> {
    assert_eq!(bytes.len() % 4, 0);
    // Read words in place: a large canvas is hundreds of megabytes, so avoid a second copy.
    let len = bytes.len() / 4;
    let word = |i: usize| u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    let mut i = 0;
    let max_run = i32::MAX as usize;

    while i < len {
        let mut run = 1;
        while i + run < len && word(i + run) == word(i) && run < max_run {
            run += 1;
        }
        if run >= 3 {
            out.write_all(&(run as i32).to_le_bytes())?;
            out.write_all(&word(i).to_le_bytes())?;
            i += run;
        } else {
            let start = i;
            i += run;
            while i < len && (i - start) < max_run {
                if i + 2 < len && word(i) == word(i + 1) && word(i) == word(i + 2) {
                    break;
                }
                i += 1;
            }
            let lit_len = i - start;
            out.write_all(&(-(lit_len as i32)).to_le_bytes())?;
            out.write_all(&bytes[start * 4..i * 4])?;
        }
    }
    Ok(())
}

/// Adds what [`rle_encode_u32`] compressed to `out`, which can grow to `most` bytes.
pub(crate) fn rle_decode_onto(
    encoded: &[u8],
    out: &mut Vec<u8>,
    most: usize,
) -> Result<(), String> {
    let mut rest = encoded;
    let damaged = || "A checkpoint is damaged.".to_owned();
    while let Some((header, after)) = rest.split_first_chunk::<4>() {
        let count = i32::from_le_bytes(*header);
        let size = count.unsigned_abs() as usize * 4;
        let length = if count > 0 { 4 } else { size };
        let (words, after) = after.split_at_checked(length).ok_or_else(damaged)?;
        if out.len() + size > most {
            return Err(damaged());
        }
        if count > 0 {
            for _ in 0..count {
                out.extend_from_slice(words);
            }
        } else {
            out.extend_from_slice(words);
        }
        rest = after;
    }
    Ok(())
}

pub(crate) fn rle_decode_u32(encoded: &[u8], expected_bytes: usize) -> Result<Vec<u8>, String> {
    if !expected_bytes.is_multiple_of(4) {
        return Err("Invalid expected project size.".into());
    }
    let expected_words = expected_bytes / 4;
    let mut words = Vec::with_capacity(expected_words);
    let mut pos = 0;
    while pos < encoded.len() {
        if pos + 4 > encoded.len() {
            return Err("Truncated RLE header in .pigment file.".into());
        }
        let header = i32::from_le_bytes(encoded[pos..pos + 4].try_into().unwrap());
        pos += 4;
        if header > 0 {
            let count = header as usize;
            if pos + 4 > encoded.len() {
                return Err("Truncated RLE run word in .pigment file.".into());
            }
            let word = u32::from_le_bytes(encoded[pos..pos + 4].try_into().unwrap());
            pos += 4;
            if words.len() + count > expected_words {
                return Err("Corrupt RLE run exceeds project buffer size.".into());
            }
            words.resize(words.len() + count, word);
        } else if header < 0 {
            let count = header.unsigned_abs() as usize;
            let byte_len = count * 4;
            if pos + byte_len > encoded.len() || words.len() + count > expected_words {
                return Err("Corrupt RLE literal block in .pigment file.".into());
            }
            for chunk in encoded[pos..pos + byte_len].chunks_exact(4) {
                words.push(u32::from_le_bytes(chunk.try_into().unwrap()));
            }
            pos += byte_len;
        } else {
            return Err("Invalid zero RLE header in .pigment file.".into());
        }
    }
    if words.len() != expected_words {
        return Err(format!(
            "Project buffer size mismatch: got {} words, expected {}.",
            words.len(),
            expected_words
        ));
    }
    Ok(bytemuck::cast_slice(&words).to_vec())
}

#[cfg(test)]
pub fn write_project(path: &Path, meta: ProjectMeta, gpu_bytes: &[u8]) -> Result<(), String> {
    ProjectWriter::new(path, meta, &[gpu_bytes])?.finish()
}

/// Writes a project part by part, so a film with many drawings never has to fit in memory.
/// The file appears at its path when it is finished, and an unfinished one goes away.
pub struct ProjectWriter {
    file: BufWriter<tempfile::NamedTempFile>,
    path: PathBuf,
}

impl ProjectWriter {
    /// Starts the file with the painting itself.
    pub fn new(path: &Path, mut meta: ProjectMeta, layers: &[&[u8]]) -> Result<Self, String> {
        let expected = CanvasDims::new(meta.canvas_width, meta.canvas_height).project_bytes();
        let state = layers.last().copied().unwrap_or_default();
        if state.len() < BRUSH_BYTES as usize
            || layers.iter().map(|layer| layer.len() as u64).sum::<u64>() != expected
        {
            return Err("Unexpected GPU buffer size for project save.".into());
        }
        meta.loads = reservoir_loads(state);
        let meta_json = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
        let meta_len =
            u32::try_from(meta_json.len()).map_err(|_| "Metadata too large.".to_string())?;

        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let file = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
        let mut writer = Self {
            file: BufWriter::with_capacity(1 << 20, file),
            path: path.to_owned(),
        };
        let file = &mut writer.file;
        let magic = if meta.plates.is_some() {
            MAGIC_PLATES
        } else {
            MAGIC
        };
        file.write_all(magic)
            .and_then(|()| file.write_all(&meta_len.to_le_bytes()))
            .and_then(|()| file.write_all(&meta_json))
            .map_err(|e| e.to_string())?;
        if meta.plates.is_some() {
            write_section(file, layers).map_err(|e| e.to_string())?;
        } else {
            for layer in layers {
                rle_write_u32(layer, file).map_err(|e| e.to_string())?;
            }
        }
        Ok(writer)
    }

    /// Adds the next of the parts that [`crate::plates::Plates::save`] returned.
    pub fn part(&mut self, bytes: &[u8]) -> Result<(), String> {
        write_section(&mut self.file, &[bytes]).map_err(|e| e.to_string())
    }

    pub fn finish(self) -> Result<(), String> {
        let file = self.file.into_inner().map_err(|e| e.to_string())?;
        file.persist(&self.path).map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Compresses `bytes` straight into the file and then fills in the length before them.
fn write_section(file: &mut (impl Write + Seek), layers: &[&[u8]]) -> io::Result<()> {
    let start = file.stream_position()?;
    file.write_all(&[0; 8])?;
    for layer in layers {
        rle_write_u32(layer, file)?;
    }
    let end = file.stream_position()?;
    file.seek(SeekFrom::Start(start))?;
    file.write_all(&(end - start - 8).to_le_bytes())?;
    file.seek(SeekFrom::Start(end))?;
    Ok(())
}

/// Takes the next section off the front of `bytes`.
fn read_section<'a>(bytes: &mut &'a [u8]) -> Result<&'a [u8], String> {
    let cut = || "Truncated .pigment file.".to_owned();
    let (length, rest) = bytes.split_first_chunk::<8>().ok_or_else(cut)?;
    let length = usize::try_from(u64::from_le_bytes(*length)).map_err(|_| cut())?;
    let (section, rest) = rest.split_at_checked(length).ok_or_else(cut)?;
    *bytes = rest;
    Ok(section)
}

pub fn read_project(path: &Path) -> Result<(ProjectMeta, std::sync::Arc<Vec<u8>>), String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|mut f| f.read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    read_project_bytes(&bytes)
}

fn upgrade_pigment3_to_pigment4(dims: CanvasDims, v3: &[u8]) -> Vec<u8> {
    let paint3 = (dims.atlas_width() as usize * dims.atlas_height() as usize) * 48;
    let dry3 = (dims.width as usize * dims.height as usize) * 48;
    let sub = dims.substrate_bytes() as usize;
    let ink = dims.ink_bytes() as usize;
    let sketch = dims.sketch_bytes() as usize;
    let reference = dims.ref_bytes() as usize;
    let mut out = Vec::with_capacity(dims.project_bytes() as usize);
    let expand_pigments = |src: &[u8], dst: &mut Vec<u8>| {
        for chunk in src.chunks_exact(48) {
            dst.extend_from_slice(chunk);
            dst.extend_from_slice(&[0u8; 16]);
        }
    };
    let mut pos = 0;
    expand_pigments(&v3[pos..pos + paint3], &mut out);
    pos += paint3;
    expand_pigments(&v3[pos..pos + dry3], &mut out);
    pos += dry3;
    let mid = sub + ink + sketch + reference;
    out.extend_from_slice(&v3[pos..pos + mid]);
    pos += mid;
    // BrushState: 17 Pigments + 48 bytes (slots/dims) + 6 AutoFlow (48B Pigments + 16B tail)
    expand_pigments(&v3[pos..pos + 17 * 48], &mut out);
    pos += 17 * 48;
    out.extend_from_slice(&v3[pos..pos + 48]);
    pos += 48;
    for _ in 0..6 {
        out.extend_from_slice(&v3[pos..pos + 48]);
        out.extend_from_slice(&[0u8; 16]);
        out.extend_from_slice(&v3[pos + 48..pos + 64]);
        pos += 64;
    }
    out
}

pub fn read_project_bytes(bytes: &[u8]) -> Result<(ProjectMeta, std::sync::Arc<Vec<u8>>), String> {
    if bytes.len() < 12
        || ![MAGIC, MAGIC_PLATES, LEGACY_PIGMENT3].contains(&bytes[..8].try_into().unwrap())
    {
        return Err(
            "This build requires a PIGMENT3, PIGMENT4 or PIGMENT5 project; other project layouts are unsupported."
                .into(),
        );
    }
    let is_v3 = &bytes[..8] == LEGACY_PIGMENT3;
    let meta_len = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    if 12 + meta_len > bytes.len() {
        return Err("Corrupt .pigment metadata header.".into());
    }
    let mut meta: ProjectMeta =
        serde_json::from_slice(&bytes[12..12 + meta_len]).map_err(|e| e.to_string())?;
    meta.recording.upgrade_legacy_reservoirs();
    let mut payload = &bytes[12 + meta_len..];
    let dims = CanvasDims::new(meta.canvas_width, meta.canvas_height);
    if &bytes[..8] == MAGIC_PLATES {
        let mut sections = payload;
        payload = read_section(&mut sections)?;
        let plates = meta.plates.as_mut().ok_or("The plates are missing.")?;
        plates.upgrade();
        for size in plates.part_sizes(dims)? {
            let part = rle_decode_u32(read_section(&mut sections)?, size)?;
            plates.parts.push(part);
        }
    } else {
        meta.plates = None;
    }
    let gpu_bytes = if is_v3 {
        let v3_paint = dims.atlas_width() as usize * dims.atlas_height() as usize * 48;
        let v3_dry = dims.width as usize * dims.height as usize * 48;
        let v3_expected = v3_paint
            + v3_dry
            + dims.substrate_bytes() as usize
            + dims.ink_bytes() as usize
            + dims.sketch_bytes() as usize
            + dims.ref_bytes() as usize
            + (17 * 48 + 48 + 6 * 64);
        let decoded = rle_decode_u32(payload, v3_expected)?;
        upgrade_pigment3_to_pigment4(dims, &decoded)
    } else {
        rle_decode_u32(payload, dims.project_bytes() as usize)?
    };
    meta.loads = reservoir_loads(&gpu_bytes);
    Ok((meta, std::sync::Arc::new(gpu_bytes)))
}

pub fn auto_flow_state(gpu_bytes: &[u8]) -> ([bool; BRUSH_COUNT], [bool; BRUSH_COUNT]) {
    let start = gpu_bytes.len() - BRUSH_BYTES as usize + crate::gpu::PRE_FLOW_BRUSH_BYTES as usize;
    let enabled = std::array::from_fn(|i| {
        u32::from_le_bytes(
            gpu_bytes[start + i * AUTO_FLOW_BYTES + PIGMENT_BYTES
                ..start + i * AUTO_FLOW_BYTES + PIGMENT_BYTES + 4]
                .try_into()
                .unwrap(),
        ) != 0
    });
    let ready = std::array::from_fn(|i| {
        gpu_bytes[start + i * AUTO_FLOW_BYTES..start + i * AUTO_FLOW_BYTES + 32]
            .chunks_exact(4)
            .any(|v| f32::from_le_bytes(v.try_into().unwrap()) > 0.0)
    });
    (enabled, ready)
}
