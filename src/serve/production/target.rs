//! Turn an aligned study into reviewable, replayable oil gestures.
use super::*;
use crate::color_mix;
type Recipe = [f32; 8];

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
enum Stage {
    #[default]
    Block,
    Model,
    Detail,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetPlan {
    target: PathBuf,
    include: Option<PathBuf>,
    protect: Option<PathBuf>,
    direction_map: Option<PathBuf>,
    turn_deg: Option<f32>,
    material: Option<String>,
    #[serde(default)]
    stage: Stage,
    palette_size: Option<usize>,
    palette: Option<Vec<Recipe>>,
    diameter: Option<u32>,
    spacing: Option<u32>,
    seed: Option<u32>,
    threshold: Option<u8>,
    min_alpha: Option<u8>,
    start: Option<usize>,
    limit: Option<usize>,
}
#[derive(Serialize)]
struct Preset {
    name: &'static str,
    brush: BrushKind,
    diameter: u32,
    length: f32,
    pressure: f32,
    turn_deg: f32,
    direction_deg: f32,
    pickup: f32,
}
fn materials() -> Vec<Preset> {
    use BrushKind::*;
    [
        ("figure", Filbert, 23, 2.6, 0.92, 6., 90., 0.),
        ("water", Flat, 48, 4., 0.55, 8., 0., 0.32),
        ("grass", Fan, 30, 1.8, 0.45, 32., -75., 0.22),
        ("snow", Filbert, 32, 2.7, 0.55, 16., 0., 0.24),
        ("stone", PaletteKnife, 26, 2., 0.84, 22., 0., 0.35),
        ("sky", Flat, 72, 4., 0.72, 5., 0., 0.4),
        ("oil", Filbert, 36, 2.5, 0.86, 12., 0., 0.65),
    ]
    .into_iter()
    .map(
        |(name, brush, diameter, length, pressure, turn_deg, direction_deg, pickup)| Preset {
            name,
            brush,
            diameter,
            length,
            pressure,
            turn_deg,
            direction_deg,
            pickup,
        },
    )
    .collect()
}
pub(super) fn presets() -> Value {
    json!({"materials":materials(),"stages":["block","model","detail"]})
}

// Merge equal scanline spans vertically. Rectangles are disjoint by construction.
fn rectangles(
    d: CanvasDims,
    allowed: &[bool],
    bounds: [usize; 4],
) -> Result<Vec<[u32; 4]>, String> {
    let [left, top, right, bottom] = bounds;
    let mut rects: Vec<[u32; 4]> = Vec::new();
    let mut prev = HashMap::new();
    let mut row = HashMap::new();
    for y in top..bottom {
        let mut x = left;
        let offset = y * d.width as usize;
        while x < right {
            if !allowed[offset + x] {
                x += 1;
                continue;
            }
            let a = x;
            while x < right && allowed[offset + x] {
                x += 1;
            }
            let index = prev.get(&(a, x)).copied().unwrap_or_else(|| {
                rects.push([a as u32, y as u32, (x - a) as u32, 0]);
                rects.len() - 1
            });
            if rects.len() > 512 {
                return Err(
                    "Clip exceeds 512 spans. Split the region or use a smaller diameter.".into(),
                );
            }
            rects[index][3] += 1;
            row.insert((a, x), index);
        }
        std::mem::swap(&mut prev, &mut row);
        row.clear();
    }
    Ok(rects)
}

fn selection(
    d: CanvasDims,
    include: Option<PathBuf>,
    protect: Option<PathBuf>,
) -> Result<Vec<bool>, String> {
    let mut allowed = vec![true; (d.width * d.height) as usize];
    for (path, invert) in [(include, false), (protect, true)] {
        if let Some(path) = path {
            let pixels = Image::aligned(&path, d)?;
            for (a, p) in allowed.iter_mut().zip(pixels.chunks_exact(4)) {
                *a &= white(p) != invert;
            }
        }
    }
    Ok(allowed)
}

pub(super) fn plan_clip(
    d: CanvasDims,
    mask: Option<PathBuf>,
    polygon: Option<Vec<[f32; 2]>>,
    protect: Option<PathBuf>,
) -> Result<Value, String> {
    if mask.is_none() && polygon.is_none() && protect.is_none() {
        return Err("Supply mask, polygon or protect".into());
    }
    let mut allowed = selection(d, mask, protect)?;
    if let Some(poly) = polygon {
        if !(3..=512).contains(&poly.len())
            || poly
                .iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 16384.)
        {
            return Err("Use 3–512 finite polygon vertices within +/-16384".into());
        }
        for (row, pixels) in allowed.chunks_mut(d.width as usize).enumerate() {
            let y = row as f32 + 0.5;
            let mut intersections = Vec::new();
            for (&[x1, y1], &[x2, y2]) in poly.iter().zip(poly.iter().cycle().skip(1)) {
                if (y1 > y) != (y2 > y) {
                    intersections.push(x1 + (y - y1) * (x2 - x1) / (y2 - y1));
                }
            }
            intersections.sort_by(f32::total_cmp);
            let mut n = 0;
            for (x, v) in pixels.iter_mut().enumerate() {
                while n < intersections.len() && intersections[n] <= x as f32 + 0.5 {
                    n += 1
                }
                *v &= n % 2 == 1;
            }
        }
    }
    let clip = rectangles(d, &allowed, [0, 0, d.width as usize, d.height as usize])?;
    if clip.is_empty() {
        return Err("Empty clip".into());
    }
    Ok(json!({"clip":clip,"pixels":allowed.iter().filter(|v|**v).count()}))
}

fn distance(a: [u8; 3], b: [u8; 3]) -> u32 {
    (0..3).map(|i| (a[i].abs_diff(b[i]) as u32).pow(2)).sum()
}
fn palette(p: &[u8], size: usize) -> Vec<Recipe> {
    // Pick frequent, well-separated colors in a deterministic five-bit histogram.
    let mut bins = vec![(0u32, [0u64; 3]); 32768];
    for q in p.chunks_exact(4).filter(|q| q[3] >= 128) {
        let k = q[..3]
            .iter()
            .fold(0usize, |k, v| k * 32 + (*v as usize >> 3));
        bins[k].0 += 1;
        for i in 0..3 {
            bins[k].1[i] += q[i] as u64;
        }
    }
    let mut samples: Vec<_> = bins
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, c)| (n, c.map(|v| (v / n as u64) as u8), 195076u32))
        .collect();
    let mut recipes = vec![];
    for _ in 0..size {
        let Some(&(_, rgb, _)) = samples
            .iter()
            .filter(|s| s.2 > 0)
            .max_by_key(|(n, _, e)| *n as u64 * *e as u64)
        else {
            break;
        };
        recipes.push(color_mix::find(rgb).0);
        for (_, c, e) in &mut samples {
            *e = (*e).min(distance(*c, rgb))
        }
    }
    recipes
}

struct Study {
    w: usize,
    h: usize,
    p: Vec<u8>,
    allowed: Vec<bool>,
    directions: Option<Vec<u8>>,
}
impl Study {
    fn rgb(&self, i: usize) -> [u8; 3] {
        self.p[i * 4..i * 4 + 3].try_into().unwrap()
    }
    fn tangent(&self, x: usize, y: usize, r: usize, fallback: f32) -> f32 {
        let i = y * self.w + x;
        if let Some(map) = &self.directions {
            if map[i * 4 + 3] > 0 {
                return map[i * 4] as f32 * std::f32::consts::PI / 255.;
            }
        }
        let luma = |k| {
            let [r, g, b] = self.rgb(k);
            0.21 * r as f32 + 0.72 * g as f32 + 0.07 * b as f32
        };
        let (mut a, mut b, mut c) = (0., 0., 0.);
        for j in y.saturating_sub(r).max(1)..(y + r + 1).min(self.h - 1) {
            for k in x.saturating_sub(r).max(1)..(x + r + 1).min(self.w - 1) {
                let i = j * self.w + k;
                let u = luma(i + 1) - luma(i - 1);
                let v = luma(i + self.w) - luma(i - self.w);
                a += u * u;
                b += u * v;
                c += v * v;
            }
        }
        if (a - c).hypot(2. * b) < (a + c) * 0.12 + 1. {
            fallback
        } else {
            0.5 * (2. * b).atan2(a - c) + std::f32::consts::FRAC_PI_2
        }
    }
}

fn random(seed: u32, i: usize, k: u32) -> f32 {
    let mut n = seed ^ (i as u32).wrapping_mul(0x9e3779b9) ^ k.wrapping_mul(0x85ebca6b);
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb352d);
    n = (n ^ (n >> 15)).wrapping_mul(0x846ca68b);
    ((n ^ (n >> 16)) as f32 / u32::MAX as f32) * 2. - 1.
}
impl ServeSession {
    pub(super) fn target_plan(&mut self, o: TargetPlan) -> Result<Value, String> {
        let d = self.paint.dims;
        let (w, h) = (d.width as usize, d.height as usize);
        let preset = materials()
            .into_iter()
            .find(|p| p.name == o.material.as_deref().unwrap_or("oil"))
            .ok_or("Unknown material. See material_presets.")?;
        let (div, threshold, pressure) = match o.stage {
            Stage::Block => (1, None, 1.),
            Stage::Model => (2, Some(26), 0.96),
            Stage::Detail => (5, Some(40), 0.90),
        };
        let variation = o.turn_deg.unwrap_or(preset.turn_deg);
        if !(0.0..=90.0).contains(&variation) {
            return Err("turn_deg must be in 0..90".into());
        }
        let diameter = o.diameter.unwrap_or(preset.diameter / div);
        let spacing = o.spacing.unwrap_or((diameter / 2).max(1));
        let limit = o.limit.unwrap_or(64);
        let n = o.palette_size.unwrap_or(12);
        if !(1..=128).contains(&diameter)
            || !(1..=256).contains(&spacing)
            || !(1..=128).contains(&limit)
            || !(1..=48).contains(&n)
        {
            return Err(
                "Use diameter 1–128, spacing 1–256, limit 1–128 and palette_size 1–48".into(),
            );
        }
        let p = Image::aligned(&o.target, d)?;
        let mut allowed = selection(d, o.include, o.protect)?;
        let palette = if let Some(palette) = o.palette {
            if !(1..=48).contains(&palette.len()) || o.palette_size.is_some() {
                return Err("Supply 1–48 recipes or palette_size".into());
            }
            palette
                .into_iter()
                .map(gestures::ratio)
                .collect::<Result<Vec<_>, _>>()?
        } else {
            palette(&p, n)
        };
        if palette.is_empty() {
            return Err("No opaque target colors".into());
        }
        let colors: Vec<_> = palette.iter().copied().map(color_mix::painted).collect();
        let cut = o.threshold.or(threshold);
        if let Some(cut) = cut {
            let current = self.source_image(None, Some(Mode::Albedo))?;
            let alpha = self.source_image(None, Some(Mode::Transparent))?;
            for (i, a) in allowed.iter_mut().enumerate() {
                let k = 4 * i;
                *a &= alpha.p[k + 3] < o.min_alpha.unwrap_or(200)
                    || (0..3).any(|j| current.p[k + j].abs_diff(p[k + j]) > cut);
            }
        }
        for (a, q) in allowed.iter_mut().zip(p.chunks_exact(4)) {
            *a &= q[3] >= 128;
        }
        let study = Study {
            w,
            h,
            p,
            allowed,
            directions: o
                .direction_map
                .map(|path| Image::aligned(&path, d))
                .transpose()?,
        };
        let gap = spacing as usize;
        let cols = w.div_ceil(gap);
        let cells = cols * h.div_ceil(gap);
        let mut events = vec![];
        let mut next = None;
        let seed = o.seed.unwrap_or(1);
        let radius = diameter as usize;
        for cell in o.start.unwrap_or(0)..cells {
            if events.len() == limit {
                next = Some(cell);
                break;
            }
            let jitter = |k| ((0.5 + 0.36 * random(seed, cell, k)) * gap as f32) as usize;
            let x = ((cell % cols) * gap + jitter(1)).min(w - 1);
            let y = ((cell / cols) * gap + jitter(2)).min(h - 1);
            let i = y * w + x;
            if !study.allowed[i] {
                continue;
            }
            let rgb = study.rgb(i);
            let index = (0..colors.len())
                .min_by_key(|&k| distance(rgb, colors[k]))
                .unwrap();
            let r = (radius / 4).clamp(2, 9);
            let fallback = preset.direction_deg.to_radians();
            let turn = random(seed, cell, 3) * variation.to_radians();
            let angle = study.tangent(x, y, r, fallback) + turn;
            let center = [x as f32 + 0.5, y as f32 + 0.5];
            let span =
                (diameter as f32 * preset.length * (0.5 + 0.1 * random(seed, cell, 4))) as usize;
            // Follow the local tangent in both directions. Choose the nearest orientation
            // modulo pi so a sign change in the gradient cannot reverse the brush.
            let mut path = Vec::new();
            for sign in [-1., 1.] {
                let mut at = center;
                let mut theta = angle;
                for step in 1..=span {
                    let (dy, dx) = theta.sin_cos();
                    let (u, v) = (at[0] + sign * dx, at[1] + sign * dy);
                    if u < 0. || v < 0. || u >= w as f32 || v >= h as f32 {
                        break;
                    }
                    let k = v as usize * w + u as usize;
                    if !study.allowed[k] || distance(rgb, study.rgb(k)) > 48 * 48 {
                        break;
                    }
                    at = [u, v];
                    if step % 4 == 0 {
                        path.push(at);
                        let delta =
                            study.tangent(u as usize, v as usize, r, fallback) + turn - theta;
                        theta += 0.5
                            * (2. * delta)
                                .sin()
                                .atan2((2. * delta).cos())
                                .clamp(-0.7, 0.7);
                    }
                }
                if at != center && path.last() != Some(&at) {
                    path.push(at)
                }
                if sign < 0. {
                    path.reverse();
                    path.push(center)
                }
            }
            let bounds = |axis: usize, max: usize| {
                let a = path.iter().map(|v| v[axis] as usize).min().unwrap();
                let b = path.iter().map(|v| v[axis] as usize).max().unwrap();
                (a.saturating_sub(radius), (b + radius + 1).min(max))
            };
            let (left, right) = bounds(0, w);
            let (top, bottom) = bounds(1, h);
            let clip = rectangles(d, &study.allowed, [left, top, right, bottom])?;
            let brush = if matches!(o.stage, Stage::Detail) {
                BrushKind::Round
            } else {
                preset.brush
            };
            let mut mark = json!({"type":"gesture","kind":"polyline","brush":brush,"path":path,"pressure_curve":"steady","pressure":preset.pressure*pressure,"diameter":diameter,"clip":clip,"group":format!("target-{}-{}",preset.name,div),"pickup":preset.pickup,"recipe":palette[index],"auto_flow":true});
            if path.len() == 1 {
                mark["kind"] = json!("dab");
                mark["path"] = json!([center]);
            }
            gestures::expand(mark.clone())?;
            events.push(mark);
        }
        Ok(
            json!({"events":events,"next":next,"palette":palette,"predicted_rgb":colors,"diameter":diameter,"spacing":gap,"cells":cells,"revision":self.revision}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn target_tangent_and_selection() {
        let d = CanvasDims {
            width: 8,
            height: 8,
        };
        let p = (0..64)
            .flat_map(|i| {
                if i % 8 >= 4 {
                    [255u8; 4]
                } else {
                    [0, 0, 0, 255]
                }
            })
            .collect();
        let s = Study {
            w: 8,
            h: 8,
            p,
            allowed: vec![true; 64],
            directions: None,
        };
        assert!(s.tangent(4, 4, 2, 0.).cos().abs() < 0.01);
        let clip = plan_clip(
            d,
            None,
            Some(vec![[1., 1.], [6., 1.], [6., 5.], [1., 5.]]),
            None,
        )
        .unwrap();
        assert_eq!(clip["clip"], json!([[1, 1, 5, 4]]));
        assert_eq!(palette(&s.p, 8).len(), 2);
    }
    #[test]
    fn dx12_target_plan_clip_replay() {
        let mut s = ServeSession::new().unwrap();
        let mut call = |req: Value| {
            s.handle_inner(serde_json::from_value(req).unwrap())
                .unwrap()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("target.png");
        let saved = dir.path().join("save.json.gz");
        let before = dir.path().join("before.png");
        let after = dir.path().join("after.png");
        let d = CanvasDims {
            width: 256,
            height: 160,
        };
        call(json!({"op":"set_canvas_size","width":256,"height":160}));
        let mut p = vec![0; 256 * 160 * 4];
        for i in 0..256 * 160 {
            if i % 256 >= 100 && i % 256 < 150 && i / 256 > 50 && i / 256 < 110 && i % 256 != 125 {
                p[4 * i..4 * i + 4].copy_from_slice(&[200, 20, 10, 255]);
            }
        }
        Image { d, p: p.clone() }.save(&path).unwrap();
        let req = json!({"op":"plan_target","target":path,"material":"figure","spacing":10,"seed":11,"palette":[[0,0,0,0,0,0,1,0]]});
        let a = call(req.clone());
        assert_eq!(a, call(req));
        assert!(a["events"].as_array().unwrap().len() > 5);
        call(json!({"op":"apply","events":a["events"]}));
        call(
            json!({"op":"inspect_scale","mode":"transparent","width":256,"height":160,"out":before}),
        );
        let painted = Image::open(&before).unwrap().p;
        let mut count = 0;
        for (mask, actual) in p.chunks_exact(4).zip(painted.chunks_exact(4)) {
            if mask[3] == 0 {
                assert_eq!(actual[3], 0)
            } else if actual[3] > 0 {
                count += 1
            }
        }
        assert!(count > 500);
        let detail = call(
            json!({"op":"plan_target","stage":"detail","target":path,"threshold":255,"min_alpha":0}),
        );
        assert_eq!(detail["events"], json!([]));
        call(json!({"op":"save_recording","path":saved}));
        std::fs::remove_file(path).unwrap();
        call(json!({"op":"load_recording","path":saved}));
        call(
            json!({"op":"inspect_scale","mode":"transparent","width":256,"height":160,"out":after}),
        );
        assert_eq!(painted, Image::open(&after).unwrap().p);
    }
}
