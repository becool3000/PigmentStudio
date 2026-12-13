"""Fit Studio's brushed-metal direct light response. Run from repo root with NumPy."""
import os
os.environ["OPENBLAS_NUM_THREADS"] = "1"
from pathlib import Path
import numpy as np

rng = np.random.default_rng(42017)


def dataset(count):
    # Sample tangent-space slope of the light/view half-vector and flake roughness.
    x = rng.random((count, 3))
    x[:, :2] **= 1.6
    u, v, rough = (x * [.75, .75, .33] + [0, 0, .12]).T
    # Midpoint integration of a 12 x 32 grid of tilted microscopic facets.
    result = np.zeros(count)
    for a in (np.arange(12) + .5) / 12 * .065 - .0325:
        for b in (np.arange(32) + .5) / 32 * .36 - .18:
            nh2 = (1 + a*u + b*v)**2 / ((1+a*a+b*b)*(1+u*u+v*v))
            d = rough**4 / (np.pi * (1 + nh2*(rough**4-1))**2)
            result += d/(4+d)
    return np.column_stack((x, np.ones(count))), result / 384


def fit():
    x, y = dataset(24000)
    test, truth = dataset(5000)
    w = rng.normal(0, .6, (4, 16))
    out = rng.normal(0, .15, 16)
    params = [w, out]
    m = [np.zeros_like(p) for p in params]
    v = [np.zeros_like(p) for p in params]
    for step in range(1, 15001):
        idx = rng.integers(len(x), size=384)
        h = np.maximum(0, x[idx] @ w)
        err = h @ out - y[idx]
        grads = [x[idx].T @ ((err[:, None]*out)*(h > 0)), h.T @ err]
        for i, g in enumerate(grads):
            m[i] = .9*m[i] + .1*g
            v[i] = .999*v[i] + .001*g*g
            params[i] -= (.006 if step < 12000 else .001)*m[i]/(np.sqrt(v[i])+1e-8)
    pred = np.maximum(0, test @ w.astype('f')) @ out.astype('f')
    error = abs(np.clip(pred, 0, .97)-truth)
    print("held-out MAE, p95, max", error.mean(), np.quantile(error,.95),error.max())
    # The existing individual flake shader samples one orientation per pixel.
    # Compare one random orientation against the same unresolved average.
    u, v, rough = (test[:, :3] * [.75, .75, .33] + [0, 0, .12]).T
    a, b = rng.uniform(-.5, .5, (2, len(test))) * np.array([[.065], [.36]])
    nh2 = (1 + a*u + b*v)**2 / ((1+a*a+b*b)*(1+u*u+v*v))
    d = rough**4 / (np.pi * (1 + nh2*(rough**4-1))**2)
    baseline = abs(d/(4+d)-truth).mean()
    print("one-facet MAE", baseline)
    assert error.mean() < baseline
    assert error.mean() < .02 and np.quantile(error,.95) < .06
    return w, out


def vec(values):
    return "vec4<f32>(" + ", ".join(f"{n:.8f}" for n in values) + ")"


def generate(w, out):
    lines = ["fn neural_flakes(x: vec4<f32>) -> f32 {", "    var sum = 0.0;"]
    for i in range(0,16,4):
        lines.append("    sum += dot(max(vec4<f32>(0.0), vec4<f32>(")
        lines.append(",\n".join("        dot(x, "+vec(c)+")" for c in w[:, i:i+4].T))
        lines.append("    )), "+vec(out[i:i+4])+");")
    lines.extend(["    return clamp(sum, 0.0, 0.97);", "}"])
    p = Path("crates/pigment-engine/src/paint.wgsl")
    s = p.read_text()
    a = s.index("// BEGIN trained flakes")
    b = s.index("// END trained flakes", a)
    p.write_text(s[:a]+"// BEGIN trained flakes\n"+"\n".join(lines)+"\n"+s[b:])


if __name__ == "__main__":
    generate(*fit())
