//! Inspection is performed on copies. No display mode changes or replay events.
use super::*;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum View {
    #[default]
    Color,
    Grayscale,
    Notan,
    Blurred,
    Mirrored,
    Edges,
    Saturation,
    Temperature,
    Wetness,
    Thickness,
}

fn luma(p: &[u8]) -> u8 {
    ((54 * p[0] as u32 + 183 * p[1] as u32 + 19 * p[2] as u32 + 128) >> 8) as u8
}
fn chroma(p: &[u8]) -> u8 {
    p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])
}
fn sat(p: &[u8]) -> u8 {
    (chroma(p) as u16 * 255 / p[0].max(p[1]).max(p[2]).max(1) as u16) as u8
}
fn edge(p: &[u8], w: usize, i: usize) -> u8 {
    let v = luma(&p[i * 4..]);
    let dx = if i % w == 0 {
        0
    } else {
        v.abs_diff(luma(&p[i * 4 - 4..]))
    };
    let dy = if i < w {
        0
    } else {
        v.abs_diff(luma(&p[(i - w) * 4..]))
    };
    dx.max(dy)
}

fn blur(src: &[u8], w: usize, h: usize, vertical: bool, r: usize) -> Vec<u8> {
    let mut out = src.to_vec();
    let (rows, n, step, stride) = if vertical { (w, h, w, 1) } else { (h, w, 1, w) };
    for row in 0..rows {
        let idx = |i: usize| 4 * (row * stride + i * step);
        let mut sum = [0u32; 3];
        let mut end = 0;
        for i in 0..n {
            while end < n.min(i + r + 1) {
                for c in 0..3 {
                    sum[c] += src[idx(end) + c] as u32;
                }
                end += 1;
            }
            if i > r {
                for c in 0..3 {
                    sum[c] -= src[idx(i - r - 1) + c] as u32;
                }
            }
            for c in 0..3 {
                out[idx(i) + c] = (sum[c] / (end - i.saturating_sub(r)) as u32) as u8;
            }
        }
    }
    out
}

pub(crate) fn filter(
    mut p: Vec<u8>,
    d: CanvasDims,
    view: View,
    threshold: Option<f32>,
) -> Result<Vec<u8>, String> {
    let cut = threshold.unwrap_or(0.5);
    if !(0.0..=1.0).contains(&cut) {
        return Err("threshold must be in 0..1".into());
    }
    let (w, h) = (d.width as usize, d.height as usize);
    match view {
        View::Color => return Ok(p),
        View::Wetness | View::Thickness => {
            return Err("Paint maps require the active headless canvas".into())
        }
        View::Mirrored => {
            for row in p.chunks_exact_mut(w * 4) {
                for x in 0..w / 2 {
                    for c in 0..4 {
                        row.swap(4 * x + c, 4 * (w - 1 - x) + c)
                    }
                }
            }
        }
        View::Blurred => {
            let r = (w.min(h) / 48).max(1);
            for _ in 0..2 {
                p = blur(&blur(&p, w, h, false, r), w, h, true, r)
            }
        }
        _ => {
            for i in (0..w * h).rev() {
                let a = &p[4 * i..];
                let v = match view {
                    View::Grayscale => [luma(a); 3],
                    View::Notan => [if luma(a) as f32 >= 255. * cut { 255 } else { 0 }; 3],
                    View::Edges => [edge(&p, w, i).saturating_mul(5); 3],
                    View::Saturation => [sat(a); 3],
                    View::Temperature => {
                        let t = (a[0] as i16 - a[2] as i16).clamp(-127, 127);
                        [(128 + t) as u8, 128, (128 - t) as u8]
                    }
                    _ => unreachable!(),
                };
                p[i * 4..i * 4 + 3].copy_from_slice(&v)
            }
        }
    }
    Ok(p)
}

pub(crate) fn analyze(p: &[u8], d: CanvasDims) -> Value {
    let mut hist = [0u32; 16];
    let mut colors = HashMap::new();
    let mut cells = [[0u64; 6]; 9];
    let (mut sx, mut sy, mut weight) = (0., 0., 0.);
    let mut ranges = [0u32; 3];
    let mut min = 255;
    let mut max = 0;
    for (i, px) in p.chunks_exact(4).enumerate() {
        let (x, y) = (i as u32 % d.width, i as u32 / d.width);
        let v = luma(px) as usize;
        hist[v / 16] += 1;
        min = min.min(v);
        max = max.max(v);
        ranges[if v < 85 {
            0
        } else if v < 170 {
            1
        } else {
            2
        }] += 1;
        let key = [px[0] / 32, px[1] / 32, px[2] / 32];
        *colors.entry(key).or_insert(0u32) += 1;
        let e = edge(p, d.width as usize, i) as u64;
        let a = &mut cells[(3 * y / d.height * 3 + 3 * x / d.width) as usize];
        let s = sat(px) as u64;
        for (k, val) in [
            1,
            v as u64,
            (v * v) as u64,
            u64::from(e >= 12),
            s,
            u64::from(px[0] > px[2]),
        ]
        .into_iter()
        .enumerate()
        {
            a[k] += val;
        }
        let salience = e as f64 * (1. + s as f64 / 255.);
        sx += (x as f64 + 0.5) * salience;
        sy += (y as f64 + 0.5) * salience;
        weight += salience;
    }
    let summarize = |a: [u64; 6]| {
        let n = a[0].max(1) as f64;
        let mean = a[1] as f64 / n;
        json!({"pixels":a[0],"mean_luma":mean,"contrast_sd":(a[2]as f64/n-mean*mean).max(0.).sqrt(),
      "edge_fraction":a[3]as f64/n,"mean_saturation":a[4]as f64/n/255.,"red_over_blue_fraction":a[5]as f64/n})
    };
    let total = std::array::from_fn(|j| cells.iter().map(|c| c[j]).sum());
    let mut top: Vec<_> = colors.into_iter().collect();
    top.sort_by_key(|(key, n)| (std::cmp::Reverse(*n), *key));
    let dominant: Vec<_> = top
        .iter()
        .take(8)
        .map(|(key, n)| json!({"rgb_bin_center":key.map(|x|x*32+16),"pixels":n}))
        .collect();
    json!({"summary":summarize(total),"grid":cells.map(summarize),"luma_histogram":hist,"luma_range":[min,max],
 "shadow_mid_light":ranges,"dominant":dominant,"edge_weighted_center":(weight>0.).then(||[sx/weight,sy/weight])})
}

fn png_size(path: &Path) -> Result<CanvasDims, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .map_err(|e| e.to_string())?;
    let (width, height) = reader.info().size();
    if width > 8192 || height > 8192 || width * height > 16_777_216 {
        return Err("Use a PNG up to 16 megapixels and 8192 on either edge".into());
    }
    Ok(CanvasDims { width, height })
}
pub(super) fn png(path: &Path) -> Result<(CanvasDims, Vec<u8>), String> {
    let d = png_size(path)?;
    Ok((d, gpu::load_png_rgba_sized(path, d.width, d.height)?))
}

pub(super) fn crop(p: &[u8], d: CanvasDims, [x, y, w, h]: [u32; 4]) -> Vec<u8> {
    let mut result = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        let start = ((row * d.width + x) * 4) as usize;
        result.extend_from_slice(&p[start..start + 4 * w as usize]);
    }
    result
}

pub(super) fn sheet(paths: &[PathBuf], out: &Path, edge: u32) -> Result<Value, String> {
    if !(1..=16).contains(&paths.len())
        || !(16..=2048).contains(&edge)
        || !out.extension().is_some_and(|s| s == "png")
    {
        return Err("Use 1–16 PNGs, a 16–2048 pixel cell and a .png output".into());
    }
    let columns = if paths.len() <= 4 {
        paths.len() as u32
    } else {
        4
    };
    let rows = (paths.len() as u32).div_ceil(columns);
    let first = png_size(&paths[0])?;
    let tile = gpu::fit_within(first, Some(edge));
    let (w, h) = (tile.width, tile.height);
    if w * h * rows * columns > 32_000_000 {
        return Err("Reduce sheet size".into());
    }
    let dims = CanvasDims {
        width: w * columns,
        height: h * rows,
    };
    let mut dst = vec![255; (dims.width * dims.height * 4) as usize];
    for (i, path) in paths.iter().enumerate() {
        png_size(path)?;
        let pixels = gpu::load_png_rgba_sized(path, w, h)?;
        let (x, y) = (i as u32 % columns * w, i as u32 / columns * h);
        for j in 0..h {
            let k = (((y + j) * dims.width + x) * 4) as usize;
            dst[k..k + 4 * w as usize]
                .copy_from_slice(&pixels[(j * w * 4) as usize..((j + 1) * w * 4) as usize]);
        }
    }
    gpu::write_png_sized(out, &dst, dims, true)?;
    Ok(json!({"out":out,"width":dims.width,"height":dims.height,"columns":columns,"sources":paths}))
}

impl ServeSession {
    pub(super) fn inspect_view(
        &mut self,
        path: Option<PathBuf>,
        region: Option<CaptureRegion>,
        sample: Option<[u32; 2]>,
        overlay: Option<f32>,
        grid: Option<u32>,
        view: View,
        threshold: Option<f32>,
        max_edge: Option<u32>,
        out: Option<PathBuf>,
    ) -> Result<Value, String> {
        let (d, raw) = if let Some(path) = path {
            png(&path)?
        } else {
            let (dev, q) = (self.device.clone(), self.queue.clone());
            let dims = self.paint.dims;
            (
                dims,
                self.shown()
                    .readback_display_region(&dev, &q, dims.canvas_bounds())?,
            )
        };
        let bounds = capture_bounds(
            d,
            Path::new("inspect.png"),
            CaptureSurface::Canvas,
            region,
            max_edge,
        )?;
        let [_, _, width, height] = bounds;
        let size = CanvasDims { width, height };
        let mut p = crop(&raw, d, bounds);
        let mut result = analyze(&p, size);
        result["bounds"] = json!(bounds);
        result["revision"] = json!(self.revision);
        if let Some([x, y]) = sample {
            if x >= d.width || y >= d.height {
                return Err("Sample outside image".into());
            }
            let offset = ((y * d.width + x) * 4) as usize;
            result["sample_rgba"] = json!(&raw[offset..offset + 4]);
        }
        if let Some(alpha) = overlay {
            if !(0.0..=1.).contains(&alpha) {
                return Err("overlay must be in 0..1".into());
            }
            let (dev, q) = (self.device.clone(), self.queue.clone());
            let dims = self.paint.dims;
            let canvas = self
                .shown()
                .readback_display_region(&dev, &q, dims.canvas_bounds())?;
            let mut diff = 0u64;
            for (i, px) in p.chunks_exact_mut(4).enumerate() {
                let (x, y) = (i as u32 % width, i as u32 / width);
                let k = (((y * dims.height / height) * dims.width + x * dims.width / width) * 4)
                    as usize;
                for c in 0..3 {
                    diff += px[c].abs_diff(canvas[k + c]) as u64;
                    px[c] =
                        (px[c] as f32 * alpha + canvas[k + c] as f32 * (1. - alpha)).round() as u8;
                }
            }
            result["mean_abs_rgb_delta"] = json!(diff as f64 / (width * height * 3) as f64);
        }
        p = filter(p, size, view, threshold)?;
        if let Some(n) = grid {
            if !(2..=64).contains(&n) {
                return Err("grid must be 2–64".into());
            }
            for (i, px) in p.chunks_exact_mut(4).enumerate() {
                let (x, y) = (i as u32 % width, i as u32 / width);
                if (x * n) % width < n || (y * n) % height < n {
                    px[..3].copy_from_slice(&[250, 65, 110]);
                }
            }
        }
        if let Some(out) = out {
            capture_bounds(d, &out, CaptureSurface::Canvas, region, max_edge)?;
            result["capture"] =
                write_capture(&out, CaptureSurface::Canvas, bounds, d, max_edge, p)?;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vision_handles_flat_and_edge_views() {
        let d = CanvasDims {
            width: 2,
            height: 1,
        };
        let p = vec![0, 0, 0, 255, 255, 255, 255, 255];
        assert_eq!(filter(p.clone(), d, View::Notan, None).unwrap(), p);
        assert_eq!(filter(p.clone(), d, View::Mirrored, None).unwrap()[0], 255);
        assert_eq!(filter(p.clone(), d, View::Edges, None).unwrap()[4], 255);
        assert_eq!(analyze(&p, d)["shadow_mid_light"], json!([1, 0, 1]));
        assert!(filter(p, d, View::Notan, Some(1.2)).is_err());
    }
}
