"""Fit Studio's thin-film TiO2-on-mica interference reflectance. Run from repo root with NumPy."""
import os
os.environ["OPENBLAS_NUM_THREADS"] = "1"
from pathlib import Path
import numpy as np

rng = np.random.default_rng(42019)

# CIE 1931 2° color matching functions and D65 SPD, 400–700 nm in 10 nm steps (matches pigment-engine).
OBSERVER = np.array([
    [0.01431, 0.000396, 0.06785, 82.7549],
    [0.04351, 0.00121, 0.2074, 91.486],
    [0.13438, 0.004, 0.6456, 93.4318],
    [0.2839, 0.0116, 1.3856, 86.6823],
    [0.34828, 0.023, 1.74706, 104.865],
    [0.3362, 0.038, 1.77211, 117.008],
    [0.2908, 0.06, 1.6692, 117.812],
    [0.19536, 0.09098, 1.28764, 114.861],
    [0.09564, 0.13902, 0.81295, 115.923],
    [0.03201, 0.20802, 0.46518, 108.811],
    [0.0049, 0.323, 0.272, 109.354],
    [0.0093, 0.503, 0.1582, 107.802],
    [0.06327, 0.71, 0.07825, 104.79],
    [0.1655, 0.862, 0.04216, 107.689],
    [0.2904, 0.954, 0.0203, 104.405],
    [0.43345, 0.99495, 0.00875, 104.046],
    [0.5945, 0.995, 0.0039, 100.0],
    [0.7621, 0.952, 0.0021, 96.3342],
    [0.9163, 0.87, 0.00165, 95.788],
    [1.0263, 0.757, 0.0011, 88.6856],
    [1.0622, 0.631, 0.0008, 90.0062],
    [1.0026, 0.503, 0.00034, 89.5991],
    [0.85445, 0.381, 0.00019, 87.6987],
    [0.6424, 0.265, 0.00005, 83.2886],
    [0.4479, 0.175, 0.00002, 83.6992],
    [0.2835, 0.107, 0.0, 80.0268],
    [0.1649, 0.061, 0.0, 80.2146],
    [0.0874, 0.032, 0.0, 82.2778],
    [0.04677, 0.017, 0.0, 78.2842],
    [0.0227, 0.00821, 0.0, 69.7213],
    [0.011359, 0.004102, 0.0, 71.6091],
])
WHITE = np.array([0.95047, 1.0, 1.08883])
BAND_WEIGHTS = (OBSERVER[:, :3] * OBSERVER[:, 3:4]) / (OBSERVER[:, :3] * OBSERVER[:, 3:4]).sum(axis=0) * WHITE
XYZ_TO_RGB = np.array([
    [3.2404542, -1.5371385, -0.4985314],
    [-0.969266, 1.8760108, 0.041556],
    [0.0556434, -0.2040259, 1.0572252],
])
WAVELENGTHS = 400.0 + 10.0 * np.arange(31)

# Linseed oil binder (n0=1.48), TiO2 film (n1=2.45), mica flake substrate (n2=1.58).
N0, N1, N2 = 1.48, 2.45, 1.58
THICKNESS_MIN, THICKNESS_SPAN = 70.0, 150.0  # nm -> [70, 220] nm


def airy_reflectance(cos_t0, thickness_nm):
    # cos_t0: (N, 1), thickness_nm: (N, 1), returns (N, 31) spectral reflectance.
    sin_t0_sq = np.maximum(0.0, 1.0 - cos_t0 * cos_t0)
    cos_t1 = np.sqrt(np.maximum(1e-6, 1.0 - (N0 / N1) ** 2 * sin_t0_sq))
    cos_t2 = np.sqrt(np.maximum(1e-6, 1.0 - (N0 / N2) ** 2 * sin_t0_sq))

    rs01 = (N0 * cos_t0 - N1 * cos_t1) / (N0 * cos_t0 + N1 * cos_t1)
    rp01 = (N1 * cos_t0 - N0 * cos_t1) / (N1 * cos_t0 + N0 * cos_t1)
    rs12 = (N1 * cos_t1 - N2 * cos_t2) / (N1 * cos_t1 + N2 * cos_t2)
    rp12 = (N2 * cos_t1 - N1 * cos_t2) / (N2 * cos_t1 + N1 * cos_t2)

    delta = (4.0 * np.pi * N1 * thickness_nm * cos_t1) / WAVELENGTHS[None, :]
    cos_d = np.cos(delta)

    def film(r01, r12):
        num = r01 * r01 + r12 * r12 + 2.0 * r01 * r12 * cos_d
        den = 1.0 + (r01 * r12) ** 2 + 2.0 * r01 * r12 * cos_d
        return num / np.maximum(den, 1e-8)

    return 0.5 * (film(rs01, rs12) + film(rp01, rp12))


def dataset(count):
    cos_t0 = rng.random((count, 1))
    thick_norm = rng.random((count, 1))
    thickness_nm = THICKNESS_MIN + THICKNESS_SPAN * thick_norm
    spec = airy_reflectance(cos_t0, thickness_nm)
    xyz = spec @ BAND_WEIGHTS
    rgb = np.clip(xyz @ XYZ_TO_RGB.T, 0.0, 1.0)
    cos_t1 = np.sqrt(np.maximum(1e-6, 1.0 - (N0 / N1) ** 2 * (1.0 - cos_t0 * cos_t0)))
    x = np.column_stack((cos_t0, thick_norm, cos_t1 * thick_norm, np.ones((count, 1))))
    return x, rgb


def fit():
    x, y = dataset(32000)
    test, truth = dataset(5000)
    h1, h2 = 24, 24
    w1 = rng.normal(0, 0.6, (4, h1))
    w2 = rng.normal(0, 0.35, (h1, h2))
    b2 = np.zeros(h2)
    out = rng.normal(0, 0.12, (h2, 3))
    params = [w1, w2, b2, out]
    m = [np.zeros_like(p) for p in params]
    v = [np.zeros_like(p) for p in params]
    for step in range(1, 25001):
        idx = rng.integers(len(x), size=512)
        z1 = np.maximum(0.0, x[idx] @ w1)
        z2 = np.maximum(0.0, z1 @ w2 + b2)
        err = (z2 @ out - y[idx]) / 512.0
        dz2 = (err @ out.T) * (z2 > 0)
        dz1 = (dz2 @ w2.T) * (z1 > 0)
        grads = [x[idx].T @ dz1, z1.T @ dz2, dz2.sum(axis=0), z2.T @ err]
        lr = 0.008 if step < 18000 else 0.0015
        for i, g in enumerate(grads):
            m[i] = 0.9 * m[i] + 0.1 * g
            v[i] = 0.999 * v[i] + 0.001 * g * g
            params[i] -= lr * m[i] / (np.sqrt(v[i]) + 1e-8)
    tz1 = np.maximum(0.0, test @ w1.astype("f"))
    tz2 = np.maximum(0.0, tz1 @ w2.astype("f") + b2.astype("f"))
    pred = np.clip(tz2 @ out.astype("f"), 0.0, 1.0)
    error = np.abs(pred - truth)
    print("held-out MAE, p95, max:", error.mean(), np.quantile(error, 0.95), error.max())
    assert error.mean() < 0.015 and np.quantile(error, 0.95) < 0.045
    return w1, w2, b2, out


def vec(values):
    return "vec4<f32>(" + ", ".join(f"{n:.8f}" for n in values) + ")"


def vec3(values):
    return "vec3<f32>(" + ", ".join(f"{n:.8f}" for n in values) + ")"


def generate(w1, w2, b2, out):
    h1, h2 = w2.shape
    lines = [
        "fn neural_mica(x: vec4<f32>) -> vec3<f32> {",
    ]
    for i in range(0, h1, 4):
        lines.append(f"    let a{i // 4} = max(vec4<f32>(0.0), vec4<f32>(")
        lines.append(",\n".join("        dot(x, " + vec(c) + ")" for c in w1[:, i : i + 4].T))
        lines.append("    ));")
    lines.append("    var sum = vec3<f32>(0.0);")
    for i in range(0, h2, 4):
        lines.append(f"    let b{i // 4} = max(vec4<f32>(0.0), vec4<f32>(")
        terms = []
        for col in range(i, i + 4):
            dots = " + ".join(f"dot(a{k}, {vec(w2[k * 4 : (k + 1) * 4, col])})" for k in range(h1 // 4))
            terms.append(f"        {dots} + {b2[col]:.8f}")
        lines.append(",\n".join(terms))
        lines.append("    ));")
        for j in range(4):
            lines.append(f"    sum += b{i // 4}[{j}] * {vec3(out[i + j])};")
    lines.extend(["    return clamp(sum, vec3<f32>(0.0), vec3<f32>(1.0));", "}"])
    p = Path("crates/pigment-engine/src/paint.wgsl")
    s = p.read_text()
    if "// BEGIN trained mica" in s:
        a = s.index("// BEGIN trained mica")
        b = s.index("// END trained mica", a)
        p.write_text(s[:a] + "// BEGIN trained mica\n" + "\n".join(lines) + "\n" + s[b:])
    else:
        print("\n".join(lines))


if __name__ == "__main__":
    generate(*fit())
