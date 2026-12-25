"""Painted sheets that move over the scenes, like cels on a multiplane camera:
snow in three depths (cold and firelit), flames for every moment, sparks.
Each sheet is painted twice, over black and over white, to find how much it covers.

    python sheets.py snow|flames <shot>|sparks
"""
import math
import sys
import time

import numpy as np
from PIL import Image

from painter import Painter, mix
from shots import FPS, LENGTH, ROOT, flame
from stills import LIGHTING
from studio import Studio

OUT = ROOT / "sheets"
DRY = {"type": "dry_canvas"}
FLAT = dict(LIGHTING, enabled=False)


def shoot(s, name):
    path = s.dir / f"{name}.png"
    s.send({"op": "capture", "out": str(path)})
    return np.asarray(Image.open(path).convert("RGB"), np.float32) / 255


def cover(p, colour):
    """Paint the whole glass one colour, twice."""
    r = mix([colour])[0]["recipe"]
    ev = []
    for _ in range(2):
        for y in range(0, p.H + 60, 60):
            if y % 240 == 0:
                ev += p.load("flat", r, None)
            ev.append(p.stroke("flat", [(x, min(y, p.H - 1)) for x in np.linspace(0, p.W, 9)], 150, [1.0] * 9, 0, 1, "ground"))
        ev.append(DRY)
    return ev


def matte(dark, light, d0, l0):
    """Colour and coverage from the same strokes over a dark and a light ground."""
    span = np.maximum((l0 - d0).mean(-1), 0.2)
    a = np.clip(1 - (light - dark).mean(-1) / span, 0, 1)
    a = np.where(a < 0.06, 0, a)
    rgb = np.where(a[..., None] > 0.02, (dark - (1 - a[..., None]) * d0) / np.maximum(a, 0.02)[..., None], 0)
    return np.dstack([np.clip(rgb, 0, 1), a])


def save(path, rgba):
    path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray((rgba * 255 + 0.5).astype("uint8"), "RGBA").save(path)


SNOW = {"far": (900, 15, 4.5, "#6f8fb0", "#c98a55"), "mid": (260, 34, 8, "#a4bdd4", "#f2ae6a"), "near": (26, 105, 17, "#c3d5e4", "#ffc27a")}


def snow():
    """Flakes that cross an edge are painted on both sides, so a sheet can slide past for ever."""
    W, H = 2048, 1152
    with Studio(OUT / "session") as s:
        s.send({"op": "set_canvas_size", "width": W, "height": H})
        s.send({"op": "set_lighting", "lighting": FLAT})
        for name, (n, length, d, cold, warm) in SNOW.items():
            rng = np.random.default_rng(len(name) + n)
            flakes = []
            for _ in range(n):
                x, y = rng.uniform(0, W), rng.uniform(0, H)
                q = min(rng.lognormal(0, 0.42), 1.9)
                L, a = length * q * rng.uniform(0.6, 1.4), math.radians(160) + rng.normal(0, 0.10)
                b = a + rng.normal(0, 0.18)
                pts = np.array([(x, y), (x + math.cos(a) * L / 2, y + math.sin(a) * L / 2),
                                (x + (math.cos(a) + math.cos(b)) * L / 2, y + (math.sin(a) + math.sin(b)) * L / 2)])
                for ox in (-W, 0, W):
                    for oy in (-H, 0, H):
                        z = pts + (ox, oy)
                        if (z[:, 0] > -40).any() and (z[:, 0] < W + 40).any() and (z[:, 1] > -40).any() and (z[:, 1] < H + 40).any() \
                                and ((ox == 0 and oy == 0) or (pts[:, 0].min() < 40 or pts[:, 0].max() > W - 40 or pts[:, 1].min() < 40 or pts[:, 1].max() > H - 40)):
                            flakes.append(([tuple(v) for v in z], max(d * q, 3), [0.25, 0.75, 0.2]))
            for tone, colour in (("cold", cold), ("warm", warm)):
                recipe, seen = mix([colour])[0]["recipe"], []
                for ground in ("#000000", "#ffffff"):
                    s.send({"op": "apply", "events": [{"type": "clear", "surface": "canvas"}]})
                    p = Painter(s, W, H, seed=5)
                    if ground == "#000000":                          # the canvas itself is white
                        s.apply(cover(p, ground))
                    empty = shoot(s, "empty")
                    for i in range(0, len(flakes), 40):
                        p.marks(recipe, flakes[i:i + 40], laydown=1.0, name="snow", dry=False)
                    s.apply([DRY])
                    seen.append((empty, shoot(s, "full")))
                save(OUT / f"snow_{name}_{tone}.png", matte(seen[0][1], seen[1][1], seen[0][0], seen[1][0]))
                print(name, tone, len(flakes), flush=True)


FW, FH, FX, FY, FS = 640, 640, 320, 500, 300          # a flame sheet: wick at (FX, FY), calm height FS


def flames(shot):
    """One painted flame for every twelfth of a second, white first because fire on dark paint dries dull."""
    t0, n = time.time(), round(LENGTH[shot] * 12)
    with Studio(OUT / f"session_{shot}") as s:
        s.send({"op": "set_canvas_size", "width": FW, "height": FH})
        s.send({"op": "set_lighting", "lighting": FLAT})
        keys = ("black", "white", "rim", "orange", "yellow", "core")
        r = dict(zip(keys, (m["recipe"] for m in mix(["#000000", "#ffffff", "#d8541a", "#f58a1e", "#ffc23c", "#fff0b4"]))))
        for i in range(n):
            f = flame(shot, i / 12)
            if f is None:
                continue
            h, lean = f[0] * FS, f[1]
            curl = (0.045 * math.sin(i * 1.9) + 0.03 * math.sin(i * 3.1 + 1)) * (1 + abs(lean))
            layers = []
            for key, sc, b0, b1 in (("white", 0.98, -0.06, 1.02), ("rim", 0.98, -0.06, 1.02), ("white", 0.80, -0.02, 0.90), ("orange", 0.80, -0.03, 0.92),
                                    ("white", 0.62, 0.02, 0.76), ("yellow", 0.62, 0.02, 0.77), ("white", 0.42, 0.08, 0.60), ("core", 0.42, 0.08, 0.60)):
                T = np.linspace(0, 1, 14)
                up = b0 + (b1 - b0) * T
                # A bent flame keeps its length: what it gains sideways it loses in height.
                th = lean * np.clip(up, 0, 1.1) ** 0.8
                px = FX + h * up * np.sin(th) + h * curl * np.sin(up * 4.5) * up
                py = FY - h * up * np.cos(th)
                q = [max(0.012, sc * math.sin(math.pi * min(1, t * 0.90 + 0.10) ** 0.62) ** 0.9) for t in T]
                layers.append((key, list(zip(np.clip(px, 1, FW - 2), np.clip(py, 1, FH - 2))), max(h * 0.46 * (1 - 0.12 * min(abs(lean), 1.2)), 10), q))
            seen = []
            for ground in ("#000000", "#ffffff"):
                s.send({"op": "apply", "events": [{"type": "clear", "surface": "canvas"}]})
                p = Painter(s, FW, FH, seed=i)
                if ground == "#000000":
                    s.apply(cover(p, ground))
                empty = shoot(s, "empty")
                for key, pts, d, q in layers:
                    p.marks(r[key], [(pts, d, q)], name="flame")
                seen.append((empty, shoot(s, "full")))
            z = matte(seen[0][1], seen[1][1], seen[0][0], seen[1][0])
            e = np.clip((z[..., 3] - 0.25) / 0.6, 0, 1)                      # no grey fringe of thin white paint
            z[..., 3] = e * e * (3 - 2 * e)
            save(OUT / "flame" / shot / f"{i:03d}.png", z)
    print(shot, "flames", round(time.time() - t0), "s", flush=True)


if __name__ == "__main__":
    OUT.mkdir(exist_ok=True)
    if sys.argv[1] == "snow":
        snow()
    else:
        for shot in sys.argv[2].split(","):
            flames(shot)
