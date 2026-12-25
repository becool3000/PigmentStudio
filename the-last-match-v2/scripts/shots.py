"""The timing sheet: what every shot does at every moment. Scene drawings change
12 times a second (the usual pace of drawn film); flame, snow and camera run on top.

    python shots.py list                     how many drawings each shot needs
    python shots.py refs <shot> [W H]        model and light each distinct drawing
"""
from __future__ import annotations

import hashlib
import json
import math
import sys
import time
from pathlib import Path

import numpy as np

import hand
import scenes

ROOT = Path(__file__).resolve().parents[1]
RATE, FPS = 12, 24
LENGTH = {"storm": 3.0, "box": 3.0, "strike": 3.25, "face": 3.75, "gust": 4.5, "light": 3.5}
ORDER = list(LENGTH)
BLACK = 1.25


def go(t, t0, t1, a=0.0, b=1.0, kind="both"):
    """Move from a to b between t0 and t1."""
    k = min(max((t - t0) / (t1 - t0), 0.0), 1.0)
    k = {"both": k * k * (3 - 2 * k), "in": k * k, "out": 1 - (1 - k) ** 2, "even": k}[kind]
    if isinstance(a, tuple):
        return tuple(p + (q - p) * k for p, q in zip(a, b))
    return a + (b - a) * k


def keys(t, *ks):
    """keys(t, (time, value), (time, value, kind) ...)"""
    v = ks[0][1]
    for (t0, a, *_), (t1, b, *k) in zip(ks, ks[1:]):
        if t >= t0:
            v = go(t, t0, t1, a, b, k[0] if k else "both")
    return v


SHIVER = [0.0, 0.022, 0.004, 0.030]


def storm(t, lit=False):
    i = int(t * RATE) // 2
    return dict(power=0.20 if lit else 0.0, lit=lit, bob=SHIVER[i % 4] * (0.5 if lit else 1.0), nod=0.0)


def box(t):
    out = keys(t, (0.35, 0.12), (0.62, 0.34, "out"), (0.80, 0.34), (1.30, 0.82, "out"))
    roll = 0.055 * math.exp(-(t - 1.25) * 4) * math.sin((t - 1.25) * 17) if t > 1.25 else 0.0
    pull = (max(out + 0.44, 0.74), 0.20 if out > 0.3 else 0.12, -0.06)
    grip = keys(t, (1.95, pull), (2.25, (1.42, 0.46, 0.02)), (2.70, tuple(scenes.BOX @ np.array([1.06, 0.0, -0.03]))))
    return dict(out=out, roll_match=roll, grip=grip if t > 1.95 else pull)


STRIKE = dict(right_to=(-0.6, -0.35, -0.7), right_back=(0.5, 0.75, -0.35),
              pinch=dict(index=(44, 66, 25), middle=(50, 62, 28), ring=(56, 60, 28), little=(56, 54, 26), gap=0.17, fan=2.2))


def strike(t):
    low, up = (0.75, 0.35, 0.55), (0.45, -0.75, 0.35)
    tip = keys(t, (0.0, (-0.30, 0.10, 0.52)), (0.25, (-0.42, 0.02, 0.42)), (0.33, (-0.42, 0.02, 0.42)), (0.58, (0.55, 0.02, 0.42), "in"),
               (0.75, (0.78, 0.10, 0.50), "out"), (1.10, (0.76, 0.10, 0.50)), (1.40, (0.10, 0.34, 0.74)), (1.62, (-0.44, 0.02, 0.42)),
               (1.80, (-0.47, 0.01, 0.415)), (2.05, (0.56, 0.02, 0.42), "in"), (2.55, (0.55, 0.55, 0.75), "out"))
    d = keys(t, (2.02, low), (2.55, up))
    fire = keys(t, (1.93, 0.0), (2.04, 1.7, "in"), (2.30, 1.15, "out"), (2.60, 0.95))
    # The jolt goes through the whole box.
    jolt = keys(t, (0.33, 0.0), (0.50, 0.035), (0.70, 0.0), (1.80, 0.0), (1.98, 0.05), (2.25, 0.0))
    return dict(out=0.0, strike=(tip, d), pose=STRIKE, fire=fire, box=(jolt, -jolt * 0.3, 0.0))


def blink(t, at, slow=1.0):
    d = abs(t - at) / (0.10 * slow)
    return max(0.0, 1 - max(0.0, d - 0.25) / 1.2)


def face(t):
    sq = keys(t, (0.7, 0.45), (1.7, -0.10), (2.5, 0.02))
    sq = max(sq, blink(t, 2.75) * 1.0)
    return dict(power=keys(t, (0.0, 0.16), (0.35, 0.30), (1.45, 1.5)), shake=go(t, 0.05, 1.25, (0.10, -0.75), (0.0, 0.0)),
                squint=sq, brow=keys(t, (0.7, 0.3), (1.7, 1.5), (2.7, 1.1)), turn=(0, go(t, 0.2, 1.5, 5, 0), 0))


def fire(t):
    """(power, lean, height) of the flame in the gust."""
    p = keys(t, (0.50, 1.5), (0.78, 0.42, "out"), (1.05, 0.55), (1.42, 0.12), (1.75, 0.16), (2.05, 0.30), (3.0, 1.62))
    lean = keys(t, (0.45, 0.0), (0.72, 1.15, "out"), (1.00, 0.75), (1.35, 1.25), (1.85, 1.00), (2.25, 0.18), (2.5, -0.08), (2.9, 0.0))
    return p, lean, keys(t, (0.50, 1.0), (0.75, 0.62), (1.05, 0.70), (1.42, 0.27), (1.75, 0.30), (2.05, 0.42), (2.95, 1.05), (3.4, 1.0))


def gust(t):
    p, lean, h = fire(t)
    cup = keys(t, (1.05, (-2.75, -2.45, 1.0)), (1.85, (-1.44, -0.55, 1.0), "out"), (2.2, (-1.50, -0.52, 1.0)))
    sq = max(keys(t, (0.5, 0.02), (0.8, 0.40), (1.15, -0.08), (2.2, -0.08), (3.1, 0.28)), blink(t, 3.55, 1.6))
    b = dict(close=1.0, power=p, gust=lean, reach=h, squint=sq,
             brow=keys(t, (0.5, 1.1), (0.75, 0.6), (1.2, 1.6), (2.3, 1.6), (3.2, 1.2)),
             turn=(keys(t, (2.6, 0.0), (3.6, -1.5)), keys(t, (0.5, 0.0), (0.9, 2.5), (2.4, 2.5), (3.8, 4.0)), 0))
    if t > 1.05:
        b["cup"] = cup
    return b


def flame(shot, t):
    """(height, lean) of the flame, 1 being a calm match. None while there is none."""
    n = math.sin(t * 23) * 0.5 + math.sin(t * 37 + 1) * 0.3 + math.sin(t * 61 + 2) * 0.2          # never quite still
    if shot == "strike":
        h = keys(t, (1.93, 0.0), (2.04, 1.35, "in"), (2.30, 0.80, "out"), (2.60, 0.86))
        lean = keys(t, (1.95, 0.7), (2.10, 0.7), (2.30, -0.25), (2.55, -0.35), (2.80, 0.12), (3.0, 0.05))
        return None if t < 1.95 else (h * (1 + 0.05 * n), lean + 0.06 * n)
    if shot == "face":
        return go(t, 0, 1.4, 0.72, 1.0) * (1 + 0.035 * n), go(t, 0.1, 1.5, -0.22, 0.04) + 0.05 * n
    if shot == "gust":
        _, lean, h = fire(t)
        h *= go(t, 2.0, 2.9, 1.0, 0.74)                      # it stays clear of the sheltering fingers
        wild = 1 + 2.0 * min(lean, 1) if lean > 0.3 else 1
        return max(h * (1 + 0.05 * n * wild), 0.12), lean + 0.07 * n * wild
    if shot == "light":
        return 1.0 + 0.10 * n, 0.12 + 0.10 * n
    return None


SCENE = {"storm": (scenes.wide, storm), "box": (scenes.hands, box), "strike": (scenes.hands, strike),
         "face": (scenes.face, face), "gust": (scenes.face, gust), "light": (scenes.wide, lambda t: storm(t, True))}


def tidy(v):
    if isinstance(v, dict):
        return {k: tidy(x) for k, x in v.items()}
    if isinstance(v, (tuple, list, np.ndarray)):
        return [tidy(x) for x in v]
    return round(float(v), 3) if isinstance(v, (float, np.floating)) else v


def sheet(shot):
    """[(key, pose)] for every 1/12 second. Equal poses share one drawing."""
    out = []
    for i in range(round(LENGTH[shot] * RATE)):
        p = tidy(SCENE[shot][1](i / RATE + 1e-6))
        out.append((hashlib.md5(json.dumps(p, sort_keys=True).encode()).hexdigest()[:8], p))
    return out


KEEP = ("img", "img_unlit", "mat", "normal", "wick", "course", "irises")


def refs(shot, W=1024, H=576, folder="anim"):
    out = ROOT / "refs" / folder / shot
    out.mkdir(parents=True, exist_ok=True)
    seen, t0 = set(), time.time()
    for key, p in sheet(shot):
        f = out / f"{key}.npz"
        if key in seen or f.exists():
            continue
        seen.add(key)
        b = SCENE[shot][0](W, H, **p)
        tmp = out / f"{key}.part.npz"
        np.savez(tmp, **{k: np.asarray(b[k], np.int32 if k == "mat" else np.float32) for k in KEEP if b.get(k) is not None})
        tmp.rename(f)                                   # the painter may already be waiting for it
    print(shot, len(seen), "drawings modelled in", round(time.time() - t0), "s", flush=True)


if __name__ == "__main__":
    if sys.argv[1] == "list":
        for s in ORDER:
            k = [a for a, _ in sheet(s)]
            print(s, len(k), "frames at 12/s,", len(set(k)), "drawings")
        print("length", sum(LENGTH.values()) + BLACK)
    else:
        for shot in sys.argv[2].split(","):
            size = [int(v) for v in sys.argv[3:5]] or [1024, 576]
            refs(shot, *size, folder="anim" if size[0] >= 1024 else "rough")
