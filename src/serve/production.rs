//! Read-only production checks. Masks use canvas coordinates and white for selected pixels.
mod target;
use super::*;
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
pub use target::TargetPlan;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Color,
    Transparent,
    Albedo,
}

struct Image {
    d: CanvasDims,
    p: Vec<u8>,
}
impl Image {
    fn open(path: &Path) -> Result<Self, String> {
        let (d, p) = vision::png(path)?;
        Ok(Self { d, p })
    }
    fn aligned(path: &Path, d: CanvasDims) -> Result<Vec<u8>, String> {
        let im = Self::open(path)?;
        if (im.d.width, im.d.height) != (d.width, d.height) {
            return Err(format!(
                "Expected {} x {} pixels in {}",
                d.width,
                d.height,
                path.display()
            ));
        }
        Ok(im.p)
    }
    fn save(&self, out: &Path) -> Result<(), String> {
        if !out
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            return Err("Use a .png output".into());
        }
        gpu::write_png_sized(out, &self.p, self.d, true)
    }
    fn scale(self, width: u32, height: u32) -> Result<Self, String> {
        if width == 0 || height == 0 || width > self.d.width || height > self.d.height {
            return Err("Use nonzero delivery dimensions no larger than the source".into());
        }
        let d = CanvasDims { width, height };
        let mut p = Vec::with_capacity((width * height * 4) as usize);
        // Alpha-weighted area average so invisible colors never bleed into cutouts.
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0u64; 4];
                let mut count = 0;
                for j in y * self.d.height / height..(y + 1) * self.d.height / height {
                    for i in x * self.d.width / width..(x + 1) * self.d.width / width {
                        let q = &self.p[((j * self.d.width + i) * 4) as usize..];
                        let a = q[3] as u64;
                        for c in 0..3 {
                            sum[c] += a * q[c] as u64;
                        }
                        sum[3] += a;
                        count += 1;
                    }
                }
                let alpha = sum[3];
                for v in &sum[..3] {
                    p.push(((v + alpha / 2) / alpha.max(1)) as u8)
                }
                p.push(((alpha + count / 2) / count) as u8);
            }
        }
        Ok(Self { d, p })
    }
    fn over(&self, mut bg: Self, x: u32, y: u32) -> Result<Self, String> {
        if x.saturating_add(self.d.width) > bg.d.width
            || y.saturating_add(self.d.height) > bg.d.height
        {
            return Err("Preview must fit inside background".into());
        }
        for (i, s) in self.p.chunks_exact(4).enumerate() {
            let w = self.d.width;
            let k = ((i as u32 / w + y) * bg.d.width + x + i as u32 % w) * 4;
            let b = &mut bg.p[k as usize..];
            let a = s[3] as u32 * 255;
            let z = b[3] as u32 * (255 - s[3] as u32);
            for c in 0..3 {
                b[c] = ((s[c] as u32 * a + b[c] as u32 * z + (a + z) / 2) / (a + z).max(1)) as u8;
            }
            b[3] = ((a + z + 127) / 255) as u8;
        }
        Ok(bg)
    }
    fn tile(&self, out: Option<PathBuf>) -> Result<Value, String> {
        let (w, h) = (self.d.width as usize, self.d.height as usize);
        if w < 2 || h < 2 {
            return Err("Tile must be at least 2 x 2".into());
        }
        let axis = |n: usize, m: usize, step: usize, stride: usize| {
            let diff = |a: usize, b: usize| {
                let mut sum = 0u64;
                for i in 0..m {
                    let x = &self.p[4 * (a * step + i * stride)..];
                    let y = &self.p[4 * (b * step + i * stride)..];
                    sum += (0..4).map(|c| x[c].abs_diff(y[c]) as u64).max().unwrap();
                }
                sum as f64 / m as f64
            };
            let seam = diff(0, n - 1);
            let worst = (1..n).map(|i| diff(i - 1, i)).fold(0., f64::max);
            json!({"seam":seam,"max_interior":worst,"review":seam>worst})
        };
        if let Some(path) = out {
            if w * h > 4_194_304 || w > 4096 || h > 4096 {
                return Err(
                    "2 x 2 preview exceeds PNG inspection limits. Omit out for metrics.".into(),
                );
            }
            let mut p = Vec::with_capacity(w * h * 16);
            for _ in 0..2 {
                for row in self.p.chunks_exact(w * 4) {
                    p.extend_from_slice(row);
                    p.extend_from_slice(row);
                }
            }
            Self {
                p,
                d: CanvasDims {
                    width: w as u32 * 2,
                    height: h as u32 * 2,
                },
            }
            .save(&path)?;
        }
        Ok(json!({"left_right":axis(w,h,1,w),"top_bottom":axis(h,w,w,1)}))
    }
}
fn white(p: &[u8]) -> bool {
    p[3] >= 128 && p[..3].iter().all(|v| *v >= 128)
}
fn components(scores: &mut [u8], w: usize) -> Value {
    let mut stack = VecDeque::new();
    let mut top = BinaryHeap::new();
    let mut count = 0;
    for i in 0..scores.len() {
        if scores[i] == 0 {
            continue;
        }
        count += 1;
        let (mut x, mut y) = (i % w, i / w);
        let (mut right, mut bottom) = (x, y);
        let mut peak = std::mem::take(&mut scores[i]);
        let mut area = 0;
        stack.push_back(i);
        while let Some(k) = stack.pop_front() {
            area += 1;
            x = x.min(k % w);
            right = right.max(k % w);
            y = y.min(k / w);
            bottom = bottom.max(k / w);
            let len = scores.len();
            let mut enqueue = |q: usize| {
                let v = std::mem::take(&mut scores[q]);
                if v != 0 {
                    peak = peak.max(v);
                    stack.push_back(q);
                }
            };
            if k % w > 0 {
                enqueue(k - 1)
            }
            if k % w + 1 < w {
                enqueue(k + 1)
            }
            if k >= w {
                enqueue(k - w)
            }
            if k + w < len {
                enqueue(k + w)
            }
        }
        top.push(Reverse((area, peak, x, y, right - x + 1, bottom - y + 1)));
        if top.len() > 64 {
            top.pop();
        }
    }
    let spots:Vec<_>=top.into_sorted_vec().into_iter().map(|Reverse((pixels,peak,x,y,width,height))|{
json!({"pixels":pixels,"peak":peak,"x":x,"y":y,"width":width,"height":height})
}).collect();
    json!({"region_count":count,"regions":spots})
}

fn analyze(
    img: Image,
    target: Option<PathBuf>,
    cut: u8,
    include: Option<PathBuf>,
    protect: Option<PathBuf>,
    out: Option<PathBuf>,
    mask: Option<PathBuf>,
) -> Result<Value, String> {
    if mask.is_some() && mask == out {
        return Err("Use separate mask and heatmap files".into());
    }
    let d = img.d;
    let read = |path: PathBuf| Image::aligned(&path, d);
    let t = target.map(read).transpose()?;
    let inc = include.map(read).transpose()?;
    let lock = protect.map(read).transpose()?;
    let mut scores = Vec::with_capacity(img.p.len() / 4);
    let (mut checked, mut flagged) = (0, 0);
    for (i, p) in img.p.chunks_exact(4).enumerate() {
        let k = i * 4;
        let mut s = 0;
        if inc.as_ref().is_none_or(|v| white(&v[k..]))
            && !lock.as_ref().is_some_and(|v| white(&v[k..]))
        {
            checked += 1;
            if let Some(q) = &t {
                let diff = (0..3).map(|c| p[c].abs_diff(q[k + c])).max().unwrap();
                if diff > cut {
                    s = diff
                }
            } else if p[3] < cut {
                s = cut - p[3]
            }
        }
        if s > 0 {
            flagged += 1
        }
        scores.push(s);
    }
    for (path, binary) in [(out, false), (mask, true)] {
        if let Some(path) = path {
            let p = scores
                .iter()
                .flat_map(|&s| {
                    if s == 0 {
                        [0, 0, 0, 255]
                    } else if binary {
                        [255; 4]
                    } else {
                        [255, 255 - s, 0, 255]
                    }
                })
                .collect();
            Image { p, d }.save(&path)?;
        }
    }
    let mut result = components(&mut scores, d.width as usize);
    result["checked_pixels"] = json!(checked);
    result["flagged_pixels"] = json!(flagged);
    result["threshold"] = json!(cut);
    Ok(result)
}

fn plan(
    im: Image,
    diameter: u32,
    recipe: [f32; 8],
    spacing: Option<u32>,
    start: usize,
) -> Result<Value, String> {
    let gap = spacing.unwrap_or((diameter / 2).max(1));
    if !(1..=256).contains(&diameter) || gap == 0 || gap > diameter {
        return Err("Use diameter 1..256 and spacing 1..diameter".into());
    }
    let recipe = gestures::ratio(recipe)?;
    let mut events = vec![];
    let w = im.d.width as usize;
    let mut next = None;
    'rows: for y in (0..im.d.height as usize).step_by(gap as usize) {
        let row = &im.p[y * w * 4..(y + 1) * w * 4];
        let mut x = 0;
        while x < w {
            if !white(&row[x * 4..]) {
                x += 1;
                continue;
            }
            let a = x;
            while x < w && white(&row[x * 4..]) {
                x += 1
            }
            let at = y * w + a;
            if at < start {
                continue;
            }
            if events.len() == 128 {
                next = Some(at);
                break 'rows;
            }
            let left = [a as f32 + 0.5, y as f32 + 0.5];
            let mut mark = json!({"type":"gesture","kind":"dab","path":[left],"group":"corrections","diameter":diameter,"recipe":recipe,"auto_flow":true});
            if x > a + 1 {
                mark["kind"] = json!("polyline");
                mark["path"] = json!([left, [x as f32 - 0.5, left[1]]]);
            }
            let height = (1..gap as usize)
                .take_while(|dy| {
                    let k = (y + dy) * w;
                    y + dy < im.d.height as usize
                        && im.p[4 * (k + a)..4 * (k + x)].chunks_exact(4).all(white)
                })
                .count()
                + 1;
            mark["clip"] = json!([[a, y, x - a, height]]);
            gestures::expand(mark.clone())?;
            events.push(mark);
        }
    }
    Ok(
        json!({"events":events,"next":next,"warning":"Oil contact is clipped to selected spans. Use spacing 1 for narrow gaps."}),
    )
}

impl ServeSession {
    fn source_image(&mut self, path: Option<PathBuf>, mode: Option<Mode>) -> Result<Image, String> {
        if let Some(path) = path {
            if mode.is_some() {
                return Err("Use mode only with a canvas source".into());
            }
            return Image::open(&path);
        }
        let (device, queue) = (self.device.clone(), self.queue.clone());
        let shown = self.shown();
        let kind = match mode.unwrap_or(Mode::Color) {
            Mode::Color => ExportKind::Color,
            Mode::Transparent => ExportKind::Transparent,
            Mode::Albedo => ExportKind::Albedo,
        };
        Ok(Image {
            d: shown.dims,
            p: shown.readback_rgba_bytes(&device, &queue, kind)?,
        })
    }
    pub(super) fn production(&mut self, req: ServeRequest) -> Result<Value, String> {
        use ServeRequest::*;
        match req {
            MaterialPresets => Ok(target::presets()),
            PlanClip {
                mask,
                polygon,
                protect,
            } => target::plan_clip(self.paint.dims, mask, polygon, protect),
            PlanTarget(options) => self.target_plan(options),
            InspectDifference {
                path,
                target,
                threshold,
                include,
                protect,
                out,
                mask,
                mode,
            } => analyze(
                self.source_image(path, mode)?,
                Some(target),
                threshold.unwrap_or(34),
                include,
                protect,
                out,
                mask,
            ),
            InspectCoverage {
                path,
                min_alpha,
                include,
                protect,
                out,
                mask,
            } => analyze(
                self.source_image(path.clone(), path.is_none().then_some(Mode::Transparent))?,
                None,
                min_alpha.unwrap_or(225),
                include,
                protect,
                out,
                mask,
            ),
            InspectTile { path, out, mode } => self.source_image(path, mode)?.tile(out),
            InspectScale {
                path,
                width,
                height,
                out,
                mode,
            } => {
                self.source_image(path, mode)?
                    .scale(width, height)?
                    .save(&out)?;
                Ok(json!({"out":out,"width":width,"height":height}))
            }
            InspectComposite {
                path,
                width,
                height,
                out,
                background,
                x,
                y,
            } => {
                let img = self
                    .source_image(path.clone(), path.is_none().then_some(Mode::Transparent))?
                    .scale(width, height)?;
                let bg = Image::open(&background)?;
                let x = x.unwrap_or(bg.d.width.saturating_sub(width) / 2);
                let y = y.unwrap_or(bg.d.height.saturating_sub(height) / 2);
                img.over(bg, x, y)?.save(&out)?;
                Ok(json!({"out":out,"x":x,"y":y,"width":width,"height":height}))
            }
            PlanCorrections {
                mask,
                diameter,
                recipe,
                spacing,
                start,
            } => {
                let d = self.paint.dims;
                plan(
                    Image {
                        d,
                        p: Image::aligned(&mask, d)?,
                    },
                    diameter,
                    recipe,
                    spacing,
                    start.unwrap_or(0),
                )
            }
            _ => unreachable!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Image {
        Image {
            d: CanvasDims {
                width: 3,
                height: 2,
            },
            p: vec![0, 255, 0, 0, 255, 0, 0, 255, 255, 0, 0, 255].repeat(2),
        }
    }
    #[test]
    fn dx12_production_repair() {
        let mut session = ServeSession::new().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mask = dir.path().join("bare.png");
        let mut call = |req: Value| {
            session
                .handle_inner(serde_json::from_value(req).unwrap())
                .unwrap()
        };
        call(json!({"op":"set_canvas_size","width":256,"height":160}));
        let before = call(json!({"op":"ping"}));
        let bare = call(json!({"op":"inspect_coverage","mask":mask,"min_alpha":1}));
        assert_eq!(bare["flagged_pixels"], 256 * 160);
        let plans = call(
            json!({"op":"plan_corrections","mask":mask,"diameter":8,"spacing":1,"recipe":[1,0,0,0,0,0,0,0]}),
        );
        assert_eq!(plans["next"], 128 * 256);
        assert_eq!(call(json!({"op":"ping"}))["revision"], before["revision"]);
        let next = call(
            json!({"op":"plan_corrections","mask":mask,"diameter":8,"spacing":1,"recipe":[1,0,0,0,0,0,0,0],"start":plans["next"]}),
        );
        assert_eq!(next["events"].as_array().unwrap().len(), 32);
        call(json!({"op":"apply","events":[plans["events"][80]]}));
        let after = call(json!({"op":"inspect_coverage","min_alpha":1}));
        assert!(after["flagged_pixels"].as_u64().unwrap() < 256 * 160);
    }
    #[test]
    fn production_masks() {
        let dir = tempfile::tempdir().unwrap();
        let mask = dir.path().join("mask.png");
        let report = analyze(sample(), None, 225, None, None, None, Some(mask.clone())).unwrap();
        assert_eq!(report["regions"][0]["pixels"], 2);
        let mut other = sample();
        other.p[0] = 255;
        other.p[4] = 0;
        let target = dir.path().join("ref.png");
        other.save(&target).unwrap();
        let report = analyze(
            sample(),
            Some(target),
            34,
            None,
            Some(mask.clone()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(report["flagged_pixels"], 1);
        assert_eq!(report["regions"][0]["x"], 1);
        let marks = plan(Image::open(&mask).unwrap(), 2, [1.; 8], None, 0).unwrap();
        assert_eq!(marks["events"].as_array().unwrap().len(), 2);
        let mut pixels = [1, 0, 1, 0, 0, 0];
        assert_eq!(components(&mut pixels, 2)["region_count"], 1);
    }
    #[test]
    fn production_preview() {
        let im = sample().scale(1, 1).unwrap();
        assert_eq!(im.p, [255, 0, 0, 170]);
        assert!(sample().scale(4, 1).is_err());
        let bg = Image {
            d: im.d,
            p: vec![0, 0, 255, 255],
        };
        assert_eq!(im.over(bg, 0, 0).unwrap().p, [170, 0, 85, 255]);
        let mut tile = sample();
        tile.p[4..8].copy_from_slice(&[128, 128, 0, 128]);
        tile.p[16..20].copy_from_slice(&[128, 128, 0, 128]);
        let v = tile.tile(None).unwrap();
        assert_eq!(v["left_right"]["review"], true);
        assert_eq!(v["top_bottom"]["review"], false);
    }
}
