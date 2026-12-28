//! Finds pigment recipes for screen colors with the same optics Studio paints with.

use crate::pigment;
use serde_json::{json, Value};

pub const CHANNELS: [&str; 8] = [
    "hansa_yellow",
    "phthalo_blue",
    "quinacridone_magenta",
    "titanium_white",
    "ultramarine_blue",
    "burnt_sienna",
    "cadmium_red",
    "bone_black",
];

/// Paint mass per pixel left by one or two firm passes.
const FILM: f32 = 0.9;
/// Extra error allowed before another pigment is worth adding to a mix.
const PIGMENT_COST: f32 = 0.15;
/// Differences above this are easy to see side by side.
const CLOSE: f32 = 4.0;

pub fn parse_hex(text: &str) -> Result<[u8; 3], String> {
    let hex = text.strip_prefix('#').unwrap_or(text);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("'{text}' is not a color. Use #rrggbb."));
    }
    let value = u32::from_str_radix(hex, 16).map_err(|err| err.to_string())?;
    Ok([(value >> 16) as u8, (value >> 8) as u8, value as u8])
}

fn oklab(rgb: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(|v| {
        let s = f32::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

pub(crate) fn painted(recipe: [f32; 8]) -> [u8; 3] {
    pigment::rgb(recipe.map(|part| part * FILM))
}

/// Perceptual distance scaled so that about 2 is just noticeable.
fn difference(a: [f32; 3], b: [f32; 3]) -> f32 {
    100.0
        * a.iter()
            .zip(b)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f32>()
            .sqrt()
}

fn normalized(mut recipe: [f32; 8]) -> Option<[f32; 8]> {
    let total: f32 = recipe.iter().sum();
    if total <= 0.0 {
        return None;
    }
    recipe.iter_mut().for_each(|part| *part /= total);
    Some(recipe)
}

pub fn find(target: [u8; 3]) -> ([f32; 8], f32) {
    let goal = oklab(target);
    let score = |recipe: [f32; 8]| {
        let used = recipe.iter().filter(|part| **part > 0.0).count() as f32;
        difference(oklab(painted(recipe)), goal) + PIGMENT_COST * used
    };
    let mut starts = Vec::new();
    for a in 0..8 {
        for b in a + 1..8 {
            for share in [0.0, 0.03, 0.1, 0.25, 0.5, 0.75, 0.9, 0.97, 1.0] {
                let mut recipe = [0.0; 8];
                recipe[a] = share;
                recipe[b] = 1.0 - share;
                starts.push((score(recipe), recipe));
            }
        }
    }
    starts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut best = starts[0];
    for mut current in starts.into_iter().take(6) {
        for step in [0.2_f32, 0.08, 0.03, 0.01, 0.004] {
            for _ in 0..24 {
                let before = current.0;
                for channel in 0..8 {
                    for change in [-current.1[channel], -step, step] {
                        let mut recipe = current.1;
                        recipe[channel] = (recipe[channel] + change).max(0.0);
                        if let Some(recipe) = normalized(recipe) {
                            let score = score(recipe);
                            if score < current.0 {
                                current = (score, recipe);
                            }
                        }
                    }
                }
                if current.0 >= before {
                    break;
                }
            }
        }
        if current.0 < best.0 {
            best = current;
        }
    }
    let recipe = best.1.map(|part| (part * 1000.0).round() / 1000.0);
    (recipe, difference(oklab(painted(recipe)), goal))
}

pub fn report(target: [u8; 3]) -> Value {
    let hex = |[r, g, b]: [u8; 3]| format!("#{r:02x}{g:02x}{b:02x}");
    let (recipe, difference) = find(target);
    let pigments: serde_json::Map<_, _> = CHANNELS
        .iter()
        .zip(recipe)
        .filter(|(_, part)| *part > 0.0)
        .map(|(name, part)| ((*name).to_string(), short(part)))
        .collect();
    let mut result = json!({
        "target": hex(target),
        "recipe": recipe.map(short),
        "pigments": pigments,
        "painted": hex(painted(recipe)),
        "difference": short((difference * 10.0).round() / 10.0),
    });
    if difference > CLOSE {
        result["note"] = "These pigments cannot reach the target. This is the closest mix.".into();
    }
    result
}

/// Avoids printing f32 rounding noise as f64 digits.
fn short(value: f32) -> Value {
    json!((f64::from(value) * 1000.0).round() / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_match_paintable_colors_and_flag_the_rest() {
        for recipe in [
            [0.03, 0.0, 0.0, 0.80, 0.0, 0.12, 0.05, 0.0],
            [0.5, 0.1, 0.0, 0.4, 0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.4, 0.6, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
        ] {
            let (found, difference) = find(painted(recipe));
            assert!(
                difference < 2.0,
                "{recipe:?} became {found:?}: {difference}"
            );
            assert!((found.iter().sum::<f32>() - 1.0).abs() < 0.01);
        }
        assert!(report([0, 255, 255])["note"].is_string());
        assert_eq!(parse_hex("#c08060"), Ok([192, 128, 96]));
        assert!(parse_hex("#c0806").is_err());
    }
}
