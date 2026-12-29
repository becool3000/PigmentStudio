//! Stateless seeded oil passes. Only expanded marks enter the recording.
use super::{gestures::ratio, BrushKind, LightingConfig};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{io::Write, path::Path};

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Tool {
    PaintGrass,
    PaintFoliage,
    PaintFur,
    PaintWater,
    PaintClouds,
    PaintTexture,
    PaintScumble,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    #[serde(rename = "type")]
    tool: Tool,
    area: [f32; 4],
    recipe: [f32; 8],
    count: usize,
    seed: Option<u64>,
    group: Option<String>,
    brush: Option<BrushKind>,
    diameter: Option<f32>,
    direction: Option<f32>,
    length: Option<f32>,
    variation: Option<f32>,
    pressure: Option<f32>,
    pickup: Option<f32>,
    laydown: Option<f32>,
    clean: Option<bool>,
    clip: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    name: String,
    layers: Vec<Layer>,
    lighting: Option<LightingConfig>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Instance {
    recipe: Recipe,
    seed: Option<u64>,
    offset: Option<[f32; 2]>,
    scale: Option<f32>,
}

struct Random(u64);
impl Random {
    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((x ^ (x >> 31)) >> 40) as f32 / 16777216.
    }
    fn signed(&mut self) -> f32 {
        2. * self.unit() - 1.
    }
}

impl Layer {
    fn emit(
        &self,
        seed: u64,
        offset: [f32; 2],
        scale: f32,
        out: &mut Vec<Value>,
    ) -> Result<(), String> {
        use BrushKind::*;
        use Tool::*;
        let [left, top, width, height] = self.area;
        let [x, y, w, h] = [
            left * scale + offset[0],
            top * scale + offset[1],
            width * scale,
            height * scale,
        ];
        let (brush, angle, size, span, pickup, laydown) = match self.tool {
            PaintGrass => (Round, -90., 3., height * 0.55, 0.85, 0.95),
            PaintFoliage => (Filbert, -30., 12., 18., 0.9, 0.95),
            PaintFur => (Round, 70., 3., 28., 1.1, 0.8),
            PaintWater => (Filbert, 0., 4., width * 0.22, 0.65, 0.8),
            PaintClouds => (SoftMop, 0., 42., width * 0.32, 1.25, 0.6),
            PaintTexture => (Flat, 20., 8., 14., 0.7, 0.85),
            PaintScumble => (Fan, 0., 24., 55., 0.16, 0.2),
        };
        let brush = self.brush.unwrap_or(brush);
        let angle = self.direction.unwrap_or(angle);
        let size = self.diameter.unwrap_or(size) * scale;
        let span = self.length.unwrap_or(span) * scale;
        let v = self.variation.unwrap_or(0.65);
        let pressure = self.pressure.unwrap_or(0.9);
        let pickup = self.pickup.unwrap_or(pickup);
        let laydown = self.laydown.unwrap_or(laydown);
        if !(1..=960).contains(&self.count)
            || out.len() + self.count + 2 > 1024
            || !(1.0..=512.).contains(&size)
            || !(1.0..=2048.).contains(&span)
            || !(0.0..=1.).contains(&v)
            || !(0.01..=1.).contains(&pressure)
            || !(0.0..=2.).contains(&pickup)
            || !(0.0..=1.).contains(&laydown)
            || !(-360.0..=360.).contains(&angle)
            || !(1.0..=4096.).contains(&w)
            || !(1.0..=4096.).contains(&h)
            || !(0.0..=4096. - w).contains(&x)
            || !(0.0..=4096. - h).contains(&y)
            || self.group.as_ref().is_some_and(|s| s.len() > 128)
        {
            return Err(
                "Invalid procedural bounds, controls or event budget. See PROCEDURAL_PAINTING.md"
                    .into(),
            );
        }
        let clip = self.clip.unwrap_or(false).then(|| {
            vec![[
                x as u32,
                y as u32,
                (x + w).ceil() as u32 - x as u32,
                (y + h).ceil() as u32 - y as u32,
            ]]
        });
        out.push(json!({"type":"set_mix","brush":brush,"recipe":ratio(self.recipe)?,"clean":self.clean.unwrap_or(true)}));
        out.push(json!({"type":"auto_flow","brush":brush,"enabled":true}));
        let mut r = Random(seed ^ self.seed.unwrap_or(0));
        let mut center = [0.; 2];
        for i in 0..self.count {
            if i % 7 == 0 {
                center = [r.unit(), r.unit()];
            }
            let (u, t) = (r.unit(), r.unit());
            let (a, b, scatter, bend, taper) = match self.tool {
                PaintGrass => (
                    center[0] + 0.06 * v * r.signed(),
                    0.68 + 0.32 * center[1],
                    0.55,
                    0.19,
                    true,
                ),
                PaintFoliage => (
                    center[0] + 0.12 * r.signed(),
                    center[1] + 0.12 * r.signed(),
                    1.35,
                    0.22,
                    false,
                ),
                PaintFur => (u, t, 0.16, 0.12, true),
                PaintWater => (u, center[1] + 0.026 * r.signed(), 0.045, 0.025, false),
                PaintClouds => (
                    center[0] + 0.2 * r.signed(),
                    center[1] + 0.11 * r.signed(),
                    0.17,
                    0.25,
                    false,
                ),
                PaintTexture => (u, t, 1.9, 0.35, false),
                PaintScumble => (u, t, 0.38, 0.16, false),
            };
            let flow = if matches!(self.tool, PaintFur) {
                (u * 5. + t * 2.).sin() * 0.52
            } else {
                0.
            };
            let theta = angle.to_radians() + v * (flow + scatter * r.signed());
            let (dy, dx) = theta.sin_cos();
            let len = span * (1. + v * 0.65 * r.signed());
            let curve = bend * len * v * r.signed();
            let d = (size * (1. + v * 0.5 * r.signed())).clamp(1., 512.);
            let p = pressure * (1. - v * 0.55 * r.unit());
            let mut samples = Vec::new();
            let steps = (len / 8.).ceil().clamp(5., 48.) as usize;
            for j in 0..=steps {
                let f = j as f32 / steps as f32;
                let along = (f - if taper { 0. } else { 0.5 }) * len;
                let arch = 4. * f * (1. - f);
                let side = curve * arch
                    + match self.tool {
                        PaintScumble | PaintTexture => d * v * 0.19 * r.signed(),
                        PaintClouds => -len * 0.16 * arch,
                        _ => 0.,
                    };
                let px = x + w * a.clamp(0., 1.) + dx * along - dy * side;
                let py = y + h * b.clamp(0., 1.) + dy * along + dx * side;
                // Keep the pen centre inside the patch for plan_marks and live batches.
                let px = px.clamp(x, x + w - 0.001);
                let py = py.clamp(y, y + h - 0.001);
                let force = p * if taper {
                    1. - 0.98 * f * f
                } else {
                    0.06 + 0.94 * arch
                };
                samples.push(json!({"x":px,"y":py,"pressure":force,"timestamp_ms":j*12}));
            }
            out.push(json!({"type":"stroke","brush":brush,"surface":"canvas","diameter":d,"group":self.group,"samples":samples,"auto_follow":true,"transfer":{"pickup":pickup,"laydown":laydown,"clip":clip}}));
        }
        Ok(())
    }
}

impl Recipe {
    fn expand(&self, seed: u64, offset: [f32; 2], scale: f32) -> Result<Vec<Value>, String> {
        if self.name.trim().is_empty()
            || self.name.len() > 128
            || !(1..=32).contains(&self.layers.len())
            || !(0.01..=32.).contains(&scale)
        {
            return Err("Use a name, 1 to 32 layers and scale 0.01 to 32".into());
        }
        let mut out = Vec::new();
        for (i, l) in self.layers.iter().enumerate() {
            l.emit(seed.wrapping_add(i as u64), offset, scale, &mut out)
                .map_err(|e| format!("layer {i}: {e}"))?;
        }
        Ok(out)
    }
}
pub(super) fn expand(mut event: Value) -> Result<Vec<Value>, String> {
    if event["type"] == "paint_recipe" {
        event.as_object_mut().unwrap().remove("type");
        if let Some(id) = event["recipe"].as_str() {
            event["recipe"] = json!(starter(id)?);
        }
        let i: Instance = serde_json::from_value(event).map_err(|e| e.to_string())?;
        i.recipe.expand(
            i.seed.unwrap_or(0),
            i.offset.unwrap_or_default(),
            i.scale.unwrap_or(1.),
        )
    } else {
        let layer: Layer = serde_json::from_value(event).map_err(|e| e.to_string())?;
        let mut out = vec![];
        layer.emit(0, [0.; 2], 1., &mut out)?;
        Ok(out)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileRecipe {
    version: u32,
    recipe: Recipe,
}
pub(super) fn file(path: &Path, save: Option<Recipe>) -> Result<Value, String> {
    if path.extension().and_then(|x| x.to_str()) != Some("json") {
        return Err("Use a .json file".into());
    }
    let recipe = if let Some(recipe) = save {
        recipe.expand(0, [0.; 2], 1.)?;
        let data = FileRecipe { version: 1, recipe };
        let bytes = serde_json::to_vec_pretty(&data).map_err(|e| e.to_string())?;
        let mut f = std::fs::File::create_new(path).map_err(|e| e.to_string())?;
        f.write_all(&bytes).map_err(|e| e.to_string())?;
        data.recipe
    } else {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(1048577).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        if bytes.len() > 1048576 {
            return Err("Recipe exceeds 1 MiB".into());
        }
        let data: FileRecipe = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if data.version != 1 {
            return Err("Unsupported recipe version".into());
        }
        data.recipe.expand(0, [0.; 2], 1.)?;
        data.recipe
    };
    Ok(json!({"event":{"type":"paint_recipe","recipe":recipe},"lighting":recipe.lighting}))
}

const STARTERS: &[(&str, &str)] = &[
    (
        "salt_marsh_grass",
        include_str!("../../demos/recipes/salt_marsh_grass.json"),
    ),
    (
        "autumn_foliage",
        include_str!("../../demos/recipes/autumn_foliage.json"),
    ),
    (
        "storm_clouds",
        include_str!("../../demos/recipes/storm_clouds.json"),
    ),
    (
        "sunlit_water",
        include_str!("../../demos/recipes/sunlit_water.json"),
    ),
    (
        "short_fur",
        include_str!("../../demos/recipes/short_fur.json"),
    ),
    (
        "weathered_stone",
        include_str!("../../demos/recipes/weathered_stone.json"),
    ),
    (
        "broken_color_meadow",
        include_str!("../../demos/recipes/broken_color_meadow.json"),
    ),
    (
        "aged_wood",
        include_str!("../../demos/recipes/aged_wood.json"),
    ),
    (
        "distant_mist",
        include_str!("../../demos/recipes/distant_mist.json"),
    ),
    (
        "ocean_foam",
        include_str!("../../demos/recipes/ocean_foam.json"),
    ),
];

fn starter(id: &str) -> Result<Recipe, String> {
    let (_, source) = STARTERS
        .iter()
        .find(|(name, _)| *name == id)
        .ok_or_else(|| format!("Unknown starter recipe '{id}'. Use list_recipes."))?;
    let file: FileRecipe = serde_json::from_str(source).map_err(|e| e.to_string())?;
    if file.version != 1 {
        return Err("Unsupported starter recipe version".into());
    }
    Ok(file.recipe)
}

pub(super) fn list() -> Result<Value, String> {
    let mut recipes = Vec::new();
    for &(id, _) in STARTERS {
        let r = starter(id)?;
        recipes.push(json!({"id":id,"name":r.name,"strokes":r.layers.iter().map(|l|l.count).sum::<usize>(),"tools":r.layers.iter().map(|l|l.tool).collect::<Vec<_>>()}));
    }
    Ok(json!({"size":[256,144],"recipes":recipes}))
}

pub(super) fn get(id: &str) -> Result<Value, String> {
    let recipe = starter(id)?;
    Ok(json!({"event":{"type":"paint_recipe","recipe":recipe},"lighting":recipe.lighting}))
}

#[test]
fn starter_library_round_trip() {
    let mut ids = std::collections::HashSet::new();
    assert_eq!(STARTERS.len(), 10);
    for &(id, _) in STARTERS {
        assert!(ids.insert(id));
        let expected = expand(get(id).unwrap()["event"].clone()).unwrap();
        assert!(!expected.is_empty());
        assert_eq!(
            expected,
            expand(json!({"type":"paint_recipe","recipe":id})).unwrap()
        );
    }
    assert!(get("../missing").is_err());
}
