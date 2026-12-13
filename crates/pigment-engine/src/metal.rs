//! Bare conductor preview in air. Johnson & Christy (1972), DOI 10.1103/PhysRevB.6.4370.
//! CC0 tabulations via refractiveindex.info database, main/{Au,Ag}/nk/Johnson.yml.
//! Wavelength (nm), gold n,k, silver n,k. Interpolate before evaluating Fresnel.
const NK: [[f32; 5]; 12] = [
    [397.4, 1.47, 1.952, 0.05, 2.07],
    [413.3, 1.46, 1.958, 0.05, 2.275],
    [430.5, 1.45, 1.948, 0.04, 2.462],
    [450.9, 1.38, 1.914, 0.04, 2.657],
    [471.4, 1.31, 1.849, 0.05, 2.869],
    [495.9, 1.04, 1.833, 0.05, 3.093],
    [520.9, 0.62, 2.081, 0.05, 3.324],
    [548.6, 0.43, 2.455, 0.06, 3.586],
    [582.1, 0.29, 2.863, 0.05, 3.858],
    [616.8, 0.21, 3.272, 0.06, 4.152],
    [659.5, 0.14, 3.697, 0.05, 4.483],
    [704.5, 0.13, 4.103, 0.04, 4.838],
];

// Unpolarized conductor Fresnel using the complex transmitted angle.
fn reflectance(n: f32, k: f32, c: f32) -> f32 {
    let s2 = 1. - c * c;
    let d = n * n - k * k - s2;
    let m = (d * d + 4. * n * n * k * k).sqrt();
    let a = ((m + d) * 0.5).max(0.).sqrt();
    let rs = (m + c * c - 2. * a * c) / (m + c * c + 2. * a * c);
    let t = m * c * c + s2 * s2;
    let rp = rs * (t - 2. * a * c * s2) / (t + 2. * a * c * s2);
    (rs + rp) * 0.5
}

pub fn append(data: &mut Vec<[[f32; 4]; 5]>) {
    // 129 cosine samples per metal after the six studio environment levels.
    for channel in [1, 3] {
        for step in 0..=128 {
            let mut xyz = [0.; 3];
            for (i, band) in data[..31].iter().enumerate() {
                let nm = 400. + 10. * i as f32;
                let j = NK.partition_point(|row| row[0] < nm);
                let (lo, hi) = (NK[j - 1], NK[j]);
                let frac = (nm - lo[0]) / (hi[0] - lo[0]);
                let sample = |col: usize| lo[col] + frac * (hi[col] - lo[col]);
                let f = reflectance(sample(channel), sample(channel + 1), step as f32 / 128.);
                for (v, w) in xyz.iter_mut().zip(band[4]) {
                    *v += w * f;
                }
            }
            let mut row = [[0.; 4]; 5];
            row[4] = [xyz[0], xyz[1], xyz[2], 0.];
            data.push(row);
        }
    }
}

#[test]
fn conductor_limits() {
    for row in NK {
        for col in [1, 3] {
            let (n, k) = (row[col], row[col + 1]);
            let normal = ((n - 1.).powi(2) + k * k) / ((n + 1.).powi(2) + k * k);
            assert!((reflectance(n, k, 1.) - normal).abs() < 0.00001);
            assert_eq!(reflectance(n, k, 0.), 1.);
            for i in 0..=128 {
                assert!((0.0..=1.0).contains(&reflectance(n, k, i as f32 / 128.)));
            }
        }
    }
}
