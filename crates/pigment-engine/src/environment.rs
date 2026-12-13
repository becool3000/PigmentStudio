//! Deterministic studio radiance and GGX-prefiltered environment levels.
//! Generated once before painting starts; the display shader only samples them.
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

type V = [f32; 3];
fn dot(a: V, b: V) -> f32 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V) -> V {
    let n = dot(a, a).sqrt();
    a.map(|v| v / n.max(1e-8))
}

/// A complete box room in camera/world space (positive Y is down).
fn room(ray: V) -> V {
    let extents = [3.0, 2.5, 3.5];
    let mut axis = 0;
    let mut distance = f32::INFINITY;
    for i in 0..3 {
        let t = extents[i] / ray[i].abs().max(1e-6);
        if t < distance {
            distance = t;
            axis = i;
        }
    }
    let hit = ray.map(|v| v * distance);
    let mut color = match axis {
        1 if ray[1] > 0.0 => [0.19, 0.13, 0.085],
        1 => [0.48, 0.50, 0.54],
        0 => [0.29, 0.31, 0.34],
        _ => [0.21, 0.23, 0.26],
    };
    // Rectangular emitters belong to fixed room surfaces. Window mullions and
    // dark surroundings provide recognizable edges even on small paint marks.
    if axis == 0 && hit[1].abs() < 1.9 && hit[2].abs() < 2.7 {
        let mullion = hit[1].abs() < 0.055 || hit[2].abs() < 0.055;
        color = if mullion {
            [0.10, 0.11, 0.12]
        } else {
            [7.0, 7.5, 8.0]
        };
    } else if axis == 1 && ray[1] < 0.0 && hit[0].abs() < 2.3 && hit[2].abs() < 2.5 {
        color = [5.5, 5.3, 5.0];
    } else if axis == 2 && hit[0].abs() < 2.1 && hit[1].abs() < 1.75 {
        color = if hit[0].abs() < 0.09 {
            [0.08, 0.09, 0.10]
        } else {
            [4.8, 4.9, 5.0]
        };
    }
    color
}

/// Shares the immutable spectral binding: first 31 entries are spectral data;
/// following entries store environment RGB in xyz, six 128x64 roughness levels.
pub fn render_spectrum() -> &'static Vec<[[f32; 4]; 5]> {
    static DATA: OnceLock<Vec<[[f32; 4]; 5]>> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut data = crate::spectrum().to_vec();
        for level in 0..6 {
            let roughness = level as f32 / 5.0;
            let alpha = roughness * roughness;
            for y in 0..64 {
                let theta = PI * (y as f32 + 0.5) / 64.0;
                for x in 0..128 {
                    let phi = TAU * (x as f32 + 0.5) / 128.0 - PI;
                    let n = [
                        theta.sin() * phi.sin(),
                        theta.cos(),
                        theta.sin() * phi.cos(),
                    ];
                    let rgb = if level == 0 {
                        room(n)
                    } else {
                        let up = if n[1].abs() < 0.99 {
                            [0., 1., 0.]
                        } else {
                            [1., 0., 0.]
                        };
                        let tangent = norm(cross(up, n));
                        let bitangent = cross(n, tangent);
                        let mut sum = [0.; 3];
                        let mut weight = 0.;
                        for i in 0u32..64 {
                            let u = (i as f32 + 0.5) / 64.;
                            let v = i.reverse_bits() as f32 * 2.3283064e-10;
                            let cos_theta = ((1. - u) / (1. + (alpha * alpha - 1.) * u)).sqrt();
                            let sin_theta = (1. - cos_theta * cos_theta).max(0.).sqrt();
                            let h = std::array::from_fn(|c| {
                                tangent[c] * sin_theta * (TAU * v).cos()
                                    + bitangent[c] * sin_theta * (TAU * v).sin()
                                    + n[c] * cos_theta
                            });
                            let nh = dot(n, h);
                            let l = norm(std::array::from_fn(|c| 2. * nh * h[c] - n[c]));
                            let w = dot(n, l).max(0.);
                            let sample = room(l);
                            for c in 0..3 {
                                sum[c] += sample[c] * w;
                            }
                            weight += w;
                        }
                        sum.map(|v| v / weight.max(1e-6))
                    };
                    let mut band = [[0.; 4]; 5];
                    band[4] = [rgb[0], rgb[1], rgb[2], 0.];
                    data.push(band);
                }
            }
        }
        crate::metal::append(&mut data);
        data
    })
}
