//! Compile high-level gestures into the same oil events as a pen. No new recording format.
use super::*;
use serde_json::{json, Value};
type Point = [f32; 2];
type Recipe = [f32; 8];

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Mark {
    kind: String,
    brush: Option<BrushKind>,
    surface: Option<SurfaceKind>,
    group: Option<String>,
    path: Vec<Point>,
    holes: Vec<Vec<Point>>,
    diameter: Option<f32>,
    speed: Option<f32>,
    pressure_curve: Option<String>,
    pressure: Option<f32>,
    clip: Option<Vec<[u32; 4]>>,
    pickup: Option<f32>,
    laydown: Option<f32>,
    recipe: Option<Recipe>,
    recipes: Vec<Recipe>,
    clean: Option<bool>,
    auto_flow: Option<bool>,
    count: Option<usize>,
    direction: f32,
    overlap: Option<f32>,
    inset: f32,
    variation: f32,
    bend: f32,
}

pub(super) fn ratio(mut c: Recipe) -> Result<Recipe, String> {
    let sum = c.iter().sum::<f32>();
    if !sum.is_finite() || sum <= 0. || c.iter().any(|v| *v < 0.) {
        return Err("Use nonnegative pigment parts with a positive sum".into());
    }
    for v in &mut c {
        *v /= sum
    }
    Ok(c)
}

fn rot([x, y]: Point, a: f32) -> Point {
    let (s, c) = a.sin_cos();
    [x * c - y * s, x * s + y * c]
}
fn bezier(p: &[Point], t: f32) -> Point {
    let mut q = [[0.; 2]; 4];
    q[..p.len()].copy_from_slice(p);
    for n in (1..p.len()).rev() {
        for i in 0..n {
            for k in 0..2 {
                q[i][k] += t * (q[i + 1][k] - q[i][k]);
            }
        }
    }
    q[0]
}
fn distance(a: Point, b: Point) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}
fn normal(a: Point, b: Point) -> Point {
    let len = distance(a, b).max(0.001);
    [(a[1] - b[1]) / len, (b[0] - a[0]) / len]
}
fn shift(a: Point, n: Point, d: f32) -> Point {
    [a[0] + d * n[0], a[1] + d * n[1]]
}

impl Mark {
    fn validate(&self) -> Result<(), String> {
        if self.path.is_empty()
            || self.path.len() + self.holes.iter().map(Vec::len).sum::<usize>() > 512
            || self
                .path
                .iter()
                .chain(self.holes.iter().flatten())
                .flatten()
                .any(|x| !(-8192.0..=8192.).contains(x))
            || !(1.0..=512.).contains(&self.diameter.unwrap_or(32.))
            || !(0.01..=100.).contains(&self.speed.unwrap_or(1.))
            || !(0.0..=1.).contains(&self.pressure.unwrap_or(1.))
            || !(0.0..=2.).contains(&self.pickup.unwrap_or(1.))
            || !(0.0..=1.).contains(&self.laydown.unwrap_or(1.))
            || !(0.0..=0.95).contains(&self.overlap.unwrap_or(0.3))
            || !(0.0..=1.).contains(&self.variation)
            || !(-512.0..=512.).contains(&self.inset)
            || !(-4096.0..=4096.).contains(&self.bend)
            || !self.direction.is_finite()
            || !(1..=64).contains(&self.count.unwrap_or(1))
        {
            return Err("Invalid gesture geometry, count, pressure, transfer or speed".into());
        }
        Ok(())
    }
    fn fill(&self, d: f32, angle: f32, paths: &mut Vec<Vec<Point>>) -> Result<(), String> {
        let rings: Vec<Vec<_>> = std::iter::once(&self.path)
            .chain(&self.holes)
            .map(|r| r.iter().map(|&p| rot(p, -angle)).collect())
            .collect();
        if rings.iter().any(|p| p.len() < 3) {
            return Err("Each polygon needs three or more vertices".into());
        }
        let low = rings[0].iter().map(|p| p[1]).fold(f32::INFINITY, f32::min) + self.inset;
        let high = rings[0]
            .iter()
            .map(|p| p[1])
            .fold(f32::NEG_INFINITY, f32::max)
            - self.inset;
        let step = d * (1. - self.overlap.unwrap_or(0.3));
        let rows = ((high - low) / step).ceil() as usize;
        if rows > 256 {
            return Err("Region exceeds 256 rows. Use a larger brush.".into());
        }
        for j in 0..rows {
            let y = low + (j as f32 + 0.5) * (high - low) / rows as f32;
            let mut spans = vec![];
            for (idx, ring) in rings.iter().enumerate() {
                let mut xs = vec![];
                for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                    if (p[1] > y) != (q[1] > y) {
                        xs.push(p[0] + (y - p[1]) * (q[0] - p[0]) / (q[1] - p[1]))
                    }
                }
                xs.sort_by(f32::total_cmp);
                for pair in xs.chunks_exact(2) {
                    if idx == 0 {
                        spans.push((pair[0] + self.inset, pair[1] - self.inset));
                        continue;
                    }
                    let (a, b) = (pair[0] - self.inset, pair[1] + self.inset);
                    if a >= b {
                        continue;
                    }
                    let mut next = vec![];
                    for (l, r) in spans {
                        if l < a {
                            next.push((l, r.min(a)))
                        }
                        if b < r {
                            next.push((b.max(l), r))
                        }
                    }
                    spans = next;
                }
            }
            for (l, r) in spans {
                if r <= l {
                    continue;
                }
                let mid = y + self.bend * 2. + self.variation * d * (j as f32 * 7.31).sin();
                let mut p = vec![
                    rot([l, y], angle),
                    rot([(l + r) / 2., mid], angle),
                    rot([r, y], angle),
                ];
                if j % 2 == 1 {
                    p.reverse()
                }
                paths.push(p);
                if paths.len() > 256 {
                    return Err("Split this region into smaller passes".into());
                }
            }
        }
        Ok(())
    }
    fn paths(&self, d: f32) -> Result<Vec<Vec<Point>>, String> {
        let p = &self.path;
        let n = self.count.unwrap_or(5);
        let mut paths = vec![];
        let dir = self.direction.to_radians();
        match self.kind.as_str() {
            "fill" | "crosshatch" => {
                self.fill(d, dir, &mut paths)?;
                if self.kind == "crosshatch" {
                    self.fill(d, dir + std::f32::consts::FRAC_PI_2, &mut paths)?
                }
            }
            "contour" => {
                if p.len() < 3 {
                    return Err("Contour needs a polygon".into());
                }
                let area: f32 = p
                    .iter()
                    .zip(p.iter().cycle().skip(1))
                    .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
                    .sum();
                let mut line = Vec::new();
                for i in 0..p.len() {
                    let a = normal(p[(i + p.len() - 1) % p.len()], p[i]);
                    let b = normal(p[i], p[(i + 1) % p.len()]);
                    let scale =
                        self.inset * area.signum() / (1. + a[0] * b[0] + a[1] * b[1]).max(0.25);
                    line.push(shift(p[i], [a[0] + b[0], a[1] + b[1]], scale))
                }
                line.push(line[0]);
                paths.push(line)
            }
            "dab" => paths.push(vec![p[0]]),
            "stippling" => {
                for j in 0..n {
                    let r = d * 0.7 * (j as f32).sqrt();
                    let [x, y] = rot([r, 0.], j as f32 * 2.4 + dir);
                    paths.push(vec![[p[0][0] + x, p[0][1] + y]])
                }
            }
            "rake" | "feather" | "scrub" | "scumble" => {
                let v = normal(p[0], *p.last().unwrap());
                for j in 0..n {
                    let mut line: Vec<_> = p
                        .iter()
                        .enumerate()
                        .map(|(i, &x)| {
                            let f = j as f32 - (n - 1) as f32 * 0.5;
                            let amount = match self.kind.as_str() {
                                "rake" => f * 1.6,
                                "feather" => f * 0.48,
                                "scrub" => f * 0.14,
                                _ => f * 0.42 + 0.36 * ((j + 3 * i) as f32 * 4.21).cos(),
                            };
                            shift(x, v, d * amount)
                        })
                        .collect();
                    if j % 2 == 1 && self.kind != "feather" {
                        line.reverse()
                    }
                    paths.push(line);
                }
            }
            "sweep" | "flick" | "drag" | "scrape" | "wash" | "polyline" => paths.push(p.clone()),
            _ => return Err(format!("Unknown gesture {}", self.kind)),
        }
        if paths.is_empty() {
            return Err("Region has no strokes".into());
        }
        Ok(paths)
    }
    fn stroke(&self, p: Vec<Point>, b: BrushKind, d: f32, j: usize) -> Result<Value, String> {
        let kind = self.kind.as_str();
        let continuous = p.len() > 4 || matches!(kind, "polyline" | "contour");
        let distance_px: f32 = p.windows(2).map(|a| distance(a[0], a[1])).sum();
        let n = if continuous {
            p.len() - 1
        } else {
            ((distance_px / 6.).ceil() as usize).clamp(2, 96)
        }
        .max(1);
        let mut samples = vec![];
        let mut last = p[0];
        let mut len = 0.;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let mut a = if continuous {
                p[i.min(p.len() - 1)]
            } else {
                bezier(&p, t)
            };
            if p.len() == 1 {
                a[0] += 0.25 * t
            }
            len += distance(last, a);
            last = a;
            let profile = self.pressure_curve.as_deref().unwrap_or(match kind {
                "sweep" | "scumble" => "taper_both",
                "flick" | "feather" => "lift",
                _ => "steady",
            });
            let q = match profile {
                "taper_both" => 0.04 + 0.96 * (std::f32::consts::PI * t).sin().max(0.).sqrt(),
                "lift" => 1. - 0.98 * t * t,
                "press" => 0.04 + 0.96 * t,
                "steady" => 1.,
                _ => return Err("Unknown pressure_curve".into()),
            };
            let pressure = q
                * self.pressure.unwrap_or(0.96)
                * (1. - self.variation * 0.35 * (1. + (j as f32 * 4.13 + t * 4.).sin()));
            samples.push(json!({"x":a[0],"y":a[1],"pressure":pressure,"timestamp_ms":(len/self.speed.unwrap_or(1.))as u32}));
        }
        let (pickup, laydown) = match kind {
            "scrape" => (2., 0.),
            "drag" => (1.7, 0.22),
            "scumble" => (0.16, 0.2),
            "wash" => (0.15, 0.07),
            "feather" => (0.72, 0.18),
            _ => (0.9, 0.96),
        };
        Ok(
            json!({"type":"stroke","brush":b,"surface":self.surface.unwrap_or(SurfaceKind::Canvas),"group":self.group,"diameter":d,
      "samples":samples,"auto_follow":true,"transfer":{"clip":self.clip,"pickup":self.pickup.unwrap_or(pickup),"laydown":self.laydown.unwrap_or(laydown)}}),
        )
    }
}

pub(super) fn expand(mut event: Value) -> Result<Vec<Value>, String> {
    let ty = event["type"].as_str().unwrap_or("").to_owned();
    if ty.starts_with("paint_") && ty != "paint_region" {
        return super::procedural::expand(event);
    }
    if !matches!(
        ty.as_str(),
        "gesture"
            | "paint_region"
            | "palette_deposit"
            | "palette_mix"
            | "palette_load"
            | "palette_swatches"
            | "palette_gradient"
    ) {
        return Ok(vec![event]);
    }
    event.as_object_mut().unwrap().remove("type");
    let mut m: Mark = serde_json::from_value(event).map_err(|e| e.to_string())?;
    m.validate()?;
    let mut out = vec![];
    let mut d = m.diameter.unwrap_or(32.);
    if ty.starts_with("palette_") {
        m.surface = Some(SurfaceKind::Palette)
    }
    match ty.as_str() {
        "paint_region" if m.kind.is_empty() => m.kind = "fill".into(),
        "palette_deposit" => {
            if m.recipe.is_none() {
                return Err("Deposit needs a recipe".into());
            }
            m.kind = "dab".into()
        }
        "palette_mix" => {
            m.kind = "scrub".into();
            m.brush.get_or_insert(BrushKind::PaletteKnife);
            m.pickup.get_or_insert(1.6);
            m.laydown.get_or_insert(0.7);
        }
        "palette_load" => {
            m.kind = "drag".into();
            m.pickup = Some(2.);
            m.laydown = Some(0.);
        }
        "palette_swatches" | "palette_gradient" => {
            let n = if ty == "palette_gradient" {
                m.count.unwrap_or(6)
            } else {
                m.recipes.len()
            };
            if !(2..=16).contains(&n)
                || m.recipes.len() > 16
                || m.recipes.len() < 2
                || (ty == "palette_gradient" && m.recipes.len() != 2)
                || m.path.len() != 2
            {
                return Err(
                    "Swatches need two endpoints and 2–16 colors. Gradients use two colors.".into(),
                );
            }
            let a = ratio(m.recipes[0])?;
            let b = ratio(m.recipes[1])?;
            for i in 0..n {
                let t = i as f32 / (n - 1) as f32;
                let recipe = if ty == "palette_gradient" {
                    std::array::from_fn(|k| a[k] * (1. - t) + b[k] * t)
                } else {
                    ratio(m.recipes[i])?
                };
                let brush = m.brush.unwrap_or(BrushKind::Round);
                out.push(json!({"type":"set_mix","brush":brush,"recipe":recipe}));
                out.push(json!({"type":"auto_flow","brush":brush,"enabled":false}));
                out.push(m.stroke(vec![bezier(&m.path, t)], brush, d, i)?);
            }
            return Ok(out);
        }
        _ => {}
    }
    let b = match m.kind.as_str() {
        "scrape" => BrushKind::PaletteKnife,
        _ => m.brush.unwrap_or(BrushKind::Round),
    };
    if m.kind == "rake" {
        d = (d / m.count.unwrap_or(5) as f32).max(1.)
    }
    if matches!(ty.as_str(), "palette_load" | "palette_mix") || m.kind == "scrape" {
        if m.recipe.is_some() {
            return Err("Mix, load and scrape use existing paint".into());
        }
        out.push(json!({"type":"auto_flow","brush":b,"enabled":false}));
        if m.clean.unwrap_or(true) {
            out.push(json!({"type":"service","brush":b,"action":{"kind":"wipe","fraction":0.0}}));
        }
    } else if let Some(recipe) = m.recipe {
        out.push(json!({"type":"set_mix","brush":b,"recipe":ratio(recipe)?,"clean":m.clean.unwrap_or(true)}));
        out.push(json!({"type":"auto_flow","brush":b,"enabled":m.auto_flow.unwrap_or(false)}));
    }
    for (j, path) in m.paths(d)?.into_iter().enumerate() {
        out.push(m.stroke(path, b, d, j)?)
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dx12_gesture_palette_loading_and_wet_map() {
        let mut s = ServeSession::new().unwrap();
        let mut call = |request: Value| {
            s.handle_inner(serde_json::from_value(request).unwrap())
                .unwrap()
        };
        call(json!({"op":"set_canvas_size","width":256,"height":160}));
        call(json!({"op":"apply","events":[
            {"type":"palette_deposit","recipe":[1,0,0,0,0,0,0,0],"path":[[80,76]],"diameter":64},
            {"type":"palette_deposit","recipe":[0,0,0,0,1,0,0,0],"path":[[123,76]],"diameter":64},
            {"type":"palette_mix","path":[[70,76],[133,76]],"diameter":25,"count":3},
            {"type":"palette_load","path":[[73,76],[129,76]],"brush":"round","diameter":18}
        ]}));
        let state = call(json!({"op":"brush_state","brush":"round"}));
        let c = &state["brushes"][0]["channels"];
        for i in [0, 4] {
            assert!(c[i].as_f64().unwrap() > 0., "{state}");
        }
        call(
            json!({"op":"apply","events":[{"type":"gesture","kind":"sweep","brush":"round","path":[[36,65],[92,56],[145,80]],"diameter":16}]}),
        );
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("wet.png");
        let capture = json!({"op":"capture","view":"wetness","out":file});
        call(capture.clone());
        assert!(vision::png(&file)
            .unwrap()
            .1
            .chunks_exact(4)
            .any(|p| p[0] > 0));
        call(json!({"op":"apply","events":[{"type":"dry_canvas"}]}));
        call(capture);
        assert!(vision::png(&file)
            .unwrap()
            .1
            .chunks_exact(4)
            .all(|p| p[0] == 0));
    }
    #[test]
    fn gesture_lifts_and_preserves_group() {
        let p=expand(json!({"type":"gesture","kind":"flick","group":"rush","path":[[40,70],[50,50],[80,80]]})).unwrap();
        assert_eq!(p[0]["group"], "rush");
        assert!(
            p[0]["samples"].as_array().unwrap().last().unwrap()["pressure"]
                .as_f64()
                .unwrap()
                < 0.05
        );
    }
    #[test]
    fn region_cuts_out_hole() {
        let p=expand(json!({"type":"paint_region","diameter":10,"path":[[0,0],[100,0],[100,100],[0,100]],"holes":[[[30,0],[60,0],[60,100],[30,100]]]})).unwrap();
        for e in p {
            for s in e["samples"].as_array().unwrap() {
                let x = s["x"].as_f64().unwrap();
                assert!(x <= 30.001 || x >= 59.999);
            }
        }
    }
}
