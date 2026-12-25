"""A gloved hand on a skeleton. Units: wrist to middle knuckle = 1.

Local frame of a right hand: +y along the fingers, +z out of the back of the
hand, so the thumb is on the -x side. Joints flex toward the palm only.
"""
from __future__ import annotations

import math
import numpy as np
from forms import COAT, FUR, GLOVE

KNUCKLE = {"index": (-0.30, 0.97, 0.01), "middle": (-0.09, 1.02, 0.045), "ring": (0.12, 0.96, 0.03), "little": (0.30, 0.85, -0.02)}
BONES = {"index": (0.47, 0.29, 0.21), "middle": (0.52, 0.33, 0.22), "ring": (0.48, 0.31, 0.21), "little": (0.38, 0.23, 0.19)}
RADIUS = {"index": 0.112, "middle": 0.115, "ring": 0.110, "little": 0.098}
SPREAD = {"index": -5, "middle": 0, "ring": 6, "little": 13}


def unit(v):
    v = np.array(v, float)
    return v / np.linalg.norm(v)


def finger(name, bends, spread=0.0):
    p, f, s = np.array(KNUCKLE[name]), 0.0, math.radians(SPREAD[name] + spread)
    out = [p]
    for bone, bend in zip(BONES[name], bends):
        f += math.radians(bend)
        p = p + bone * np.array([math.sin(s) * math.cos(f), math.cos(s) * math.cos(f), -math.sin(f)])
        out.append(p)
    return out


def thumb_to(target, base_dir=(-0.50, 0.70, -0.50), pole=(-1.0, 0.25, -0.1)):
    """Two-bone reach: the metacarpal is given, the last two joints find the target."""
    a, b = 0.36, 0.31
    root = np.array([-0.20, 0.17, -0.07])
    mcp = root + 0.47 * unit(base_dir)
    d = np.array(target) - mcp
    L = np.linalg.norm(d)
    if L > a + b - 1e-3:
        d, L = d * (a + b - 1e-3) / L, a + b - 1e-3
    u = d / L
    k = (a * a - b * b + L * L) / (2 * L)
    h = math.sqrt(max(a * a - k * k, 0))
    side = np.array(pole, float) - np.dot(pole, u) * u
    return [root, mcp, mcp + u * k + unit(side) * h, mcp + d]


def pinch(index=(38, 68, 26), middle=(46, 58, 24), ring=(54, 60, 26), little=(58, 56, 26), gap=0.15, fan=0.0):
    """Index and thumb hold something thin; the other fingers follow, a little more relaxed each."""
    f = {"index": finger("index", index), "middle": finger("middle", middle, fan), "ring": finger("ring", ring, 1.6 * fan),
         "little": finger("little", little, 2.4 * fan)}
    tip = f["index"][-1]
    # The thumb pad meets the index pad from the palm side.
    want = tip + gap * unit(np.array([-0.35, -0.75, -0.50]))
    t = thumb_to(want)
    return f, t, (tip + t[-1]) / 2


def frame(fingers_to, back_to, S=1.0, left=False):
    y = unit(fingers_to)
    z = unit(np.array(back_to, float) - np.dot(back_to, y) * y)
    return np.stack([np.cross(y, z) * (-1 if left else 1), y, z], axis=1) * S


def cradle(at, fingers_to, back_to, thumb_at, S=1.0, left=True, bends=None, base_dir=(-0.75, 0.55, -0.35), pole=(-1, 0.4, 0)):
    """An open palm under a box, fingers curling up its far side, thumb resting on top."""
    grip = np.array([0.0, 0.76, -0.17])
    M = frame(fingers_to, back_to, S, left)
    bends = bends or {"index": (8, 74, 52), "middle": (12, 70, 52), "ring": (12, 72, 52), "little": (0, 64, 40)}
    f = {k: finger(k, b, 2.0) for k, b in bends.items()}
    return f, thumb_to(np.linalg.inv(M) @ (np.array(thumb_at, float) - np.array(at, float)) + grip, base_dir, pole), grip


def place(c, pose, at, fingers_to, back_to, S=1.0, left=False, sleeve=None, cuff=0.36):
    """Model a pose with its grip point at `at`. Directions are in world space."""
    f, t, grip = pose
    M = frame(fingers_to, back_to, S, left)
    w = lambda p: M @ (np.array(p, float) - grip) + np.array(at, float)
    c.frame()
    c.group(GLOVE, amp=0.005, freq=9)
    # Back of the hand: four metacarpals that melt into one form.
    for name, k in KNUCKLE.items():
        c.cone(w((k[0] * 0.55, 0.05, -0.05)), w((k[0], k[1] - 0.03, k[2] - 0.045)), 0.150 * S, 0.128 * S, k=0.12 * S)
    c.cone(w((0.02, -0.28, -0.06)), w((0.0, 0.10, -0.06)), 0.205 * S, 0.215 * S, k=0.16 * S)            # wrist
    c.cone(w((0.20, 0.16, -0.14)), w((0.24, 0.62, -0.13)), 0.125 * S, 0.11 * S, k=0.12 * S)            # heel
    c.cone(w(t[0]), w(t[1]), 0.165 * S, 0.135 * S, k=0.14 * S)                                         # ball of the thumb
    c.cone(w(t[1]), w(t[2]), 0.132 * S, 0.118 * S, k=0.05 * S)
    c.cone(w(t[2]), w(t[3]), 0.120 * S, 0.098 * S, k=0.03 * S)
    seen = {}
    c.hands = getattr(c, "hands", [])
    c.hands.append(("left" if left else "right", seen, w(t[2]), w(t[3]), 0.16 * S))
    for name, joints in f.items():
        c.group(GLOVE, amp=0.005, freq=9)                          # own group: fingers touch but never fuse
        seen[name] = c.group_no
        r = RADIUS[name] * S
        p = [w(j) for j in joints]
        c.cone(p[0], p[1], r * 1.10, r * 1.00)
        c.cone(p[1], p[2], r * 1.02, r * 0.93, k=0.02 * S)
        c.cone(p[2], p[3], r * 0.94, r * 0.84, k=0.02 * S)
        c.ell(p[0], r * 1.18, k=0.05 * S)
    wrist = w((0.02, -0.30, -0.06))
    out = unit(wrist - w((0.0, 0.10, -0.06))) if sleeve is None else unit(np.array(sleeve, float) - wrist)
    c.group(FUR, amp=0.035, freq=10)
    c.cone(wrist - out * 0.02, wrist + out * 0.15 * S, cuff * 0.96 * S, cuff * S)
    c.group(COAT, amp=0.02, freq=4)
    c.cone(wrist + out * 0.13 * S, wrist + out * 2.6 * S, cuff * 0.96 * S, cuff * 1.5 * S)
    return w


def count(c, cam, W=640, H=360, enough=60, shown=None, lamp=(0, 0, 0)):
    """Visible pixels of every finger, so no hand is painted with one missing."""
    from maquette import Clay, render
    ids = Clay()
    ids.rows = [list(r) for r in c.rows]
    for r in ids.rows:
        r[4] = r[3]
    b = render(ids, cam, W, H, lamp, 1.5)
    glove = {int(r[3]) for r in c.rows if r[4] == GLOVE}
    on = np.isin(b["mat"], list(glove))
    lit = np.ones((H, W), bool) if shown is None else shown(b)
    report = []
    for side, seen, a, z, r in c.hands:
        n = {k: int(((b["mat"] == g) & lit).sum()) for k, g in seen.items()}
        d = np.minimum(np.linalg.norm(b["pos"] - z, axis=-1), np.linalg.norm(b["pos"] - (a + z) / 2, axis=-1))
        n["thumb"] = int((on & lit & (d < r)).sum())
        report.append((side, n, sum(v >= enough for v in n.values())))
    return report
