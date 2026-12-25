"""The explorer: head, hood, gloves, matchbox and match, modelled for maquette.py."""
from __future__ import annotations

import numpy as np
from maquette import CUT, KEEP, Clay, rot

SKIN, EYE, BEARD, FUR, COAT, GLOVE, BOXCARD, TRAY, STRIKER, WOOD, HEADRED, BROW, ROCK, SNOW, LIP, LID, WOOL = range(17)


def head(c: Clay, R, T, S=1.0, squint=0.35, brow=0.0, gaze=(0.0, 0.0), hood=True, coat=True):
    """The face looks along local +z. gaze is the iris shift in eyeball radii."""
    c.frame(R, T, S)
    c.group(SKIN)
    c.ell((0, 0.35, -0.12), (0.66, 0.74, 0.80))
    c.ell((0, -0.12, 0.14), (0.54, 0.82, 0.60), k=0.20)
    c.ell((0, -0.66, 0.30), (0.34, 0.26, 0.34), k=0.22)                       # chin
    for s in (-1, 1):
        c.cone((s * 0.10, 0.20 + brow * 0.05, 0.70), (s * 0.40, 0.21 - brow * 0.04, 0.54), 0.058, 0.050, k=0.15)
        c.ell((s * 0.35, -0.16, 0.50), (0.17, 0.13, 0.14), R=rot(roll=s * 20), k=0.16)   # cheekbone
    for s in (-1, 1):
        c.ell((s * 0.245, 0.035, 0.80), (0.155, 0.105, 0.14), k=0.13, op=CUT)    # socket
        c.ell((s * 0.38, -0.46, 0.66), (0.13, 0.22, 0.13), k=0.16, op=CUT)       # hollow cheek
    c.cone((0, 0.15, 0.665), (0, -0.17, 0.865), 0.062, 0.078, k=0.09)          # bridge
    c.ell((0, -0.20, 0.875), (0.088, 0.078, 0.085), k=0.06)
    for s in (-1, 1):
        c.ell((s * 0.088, -0.215, 0.80), (0.055, 0.052, 0.075), k=0.045)
        c.ell((s * 0.045, -0.272, 0.845), (0.026, 0.022, 0.034), k=0.025, op=CUT)

    c.group(LID)
    for s in (-1, 1):                                                       # lids around the eyeballs
        c.group(LID)
        eye = np.array([s * 0.245, 0.03, 0.555])
        c.ell(eye, 0.138)
        tilt = np.array([s * 0.10, 1.0, 0])
        up = eye + np.array([0, 0.062 - squint * 0.075, 0])
        lo = eye + np.array([0, -0.052 + squint * 0.018, 0])
        # Keep the lid shell only outside the slit between the two planes.
        c.box((eye + (up - eye + lo - eye) / 2 + np.array([0, 0, 0.12])).tolist(),
              (0.128, max((up[1] - lo[1]) / 2, 0.004), 0.12), 0.012, R=rot(roll=-s * 4), k=0.012, op=CUT)
        c.group(EYE)
        c.ell(eye, 0.118)

    c.group(LIP)
    c.cone((-0.10, -0.445, 0.735), (0.10, -0.445, 0.735), 0.034, k=0.02)

    c.group(BEARD, amp=0.020, freq=13)
    c.ell((0, -0.72, 0.34), (0.40, 0.37, 0.41))
    c.ell((0, -0.52, 0.62), (0.24, 0.11, 0.12), k=0.06)
    for s in (-1, 1):
        c.cone((s * 0.52, -0.10, 0.12), (s * 0.36, -0.66, 0.34), 0.105, 0.17, k=0.12)
        c.chain([(s * 0.02, -0.335, 0.825), (s * 0.17, -0.40, 0.755), (s * 0.29, -0.56, 0.60)], [0.052, 0.068, 0.05], k=0.06)
    c.group(BROW, amp=0.010, freq=24)
    for s in (-1, 1):
        c.chain([(s * 0.10, 0.215 + brow * 0.07, 0.765), (s * 0.27, 0.265, 0.70), (s * 0.41, 0.21 - brow * 0.05, 0.56)],
                [0.034, 0.036, 0.020], k=0.02)

    c.group(WOOL, amp=0.008, freq=16)                                       # knitted cap, pulled low
    c.ell((0, 0.37, -0.10), (0.72, 0.80, 0.86))
    c.half((0, 0.42, 0.6), (0, 1, -0.22), k=0.04)
    c.ring((0, 0.44, -0.06), 0.68, 0.80, 0.085, R=rot(pitch=78), k=0.03)
    if hood:
        c.group(COAT, amp=0.012, freq=5)
        c.ell((0, 0.22, -0.32), (1.00, 1.14, 1.06))
        c.ell((0, 0.10, 0.10), (0.80, 1.02, 1.10), k=0.05, op=CUT)
        c.half((0, 0, 0.30), (0, 0.10, -1.0), k=0.05)
        c.group(FUR, amp=0.055, freq=8)
        c.ring((0, 0.00, 0.30), 0.86, 1.02, 0.205, R=rot(pitch=-6))
    if coat:
        c.group(COAT, amp=0.012, freq=5)
        c.ell((0, -2.10, -0.45), (1.75, 1.15, 1.05))
        c.ell((0, -1.25, -0.25), (0.92, 0.42, 0.80), k=0.35)
        c.ring((0, -1.16, 0.0), 0.70, 0.62, 0.20, R=rot(pitch=80), k=0.12)     # stand-up collar


def eye_points(R, T, S=1.0, gaze=(0, 0)):
    """World centres of the irises, for painting them by hand afterwards."""
    out = []
    for s in (-1, 1):
        d = np.array([gaze[0], gaze[1], 1.0])
        d /= np.linalg.norm(d)
        out.append(R @ ((np.array([s * 0.245, 0.03, 0.555]) + d * 0.118) * S) + np.array(T, float))
    return out


# ------------------------------------------------------------------ gloves
def glove(c: Clay, wrist, palm_c, fingers, thumb, r=0.115, palm=(0.30, 0.13, 0.34), palm_R=None,
          sleeve=None, cuff=0.30):
    """A leather glove. fingers: joint lists from knuckle to tip, in world space."""
    c.group(GLOVE, amp=0.006, freq=9)
    c.box(palm_c, palm, 0.12, R=palm_R)
    c.cone(wrist, palm_c, 0.21, 0.20, k=0.14)
    for f in fingers:
        n = len(f)
        c.chain(f, [r * (1.06 - 0.20 * i / (n - 1)) for i in range(n)], k=0.05)
        for p in f[1:-1]:
            c.ell(p, r * 1.04, k=0.04)
    n = len(thumb)
    c.chain(thumb, [r * (1.25 - 0.22 * i / (n - 1)) for i in range(n)], k=0.07)
    if sleeve is not None:
        w, s = np.array(wrist, float), np.array(sleeve, float)
        d = (s - w) / np.linalg.norm(s - w)
        c.group(FUR, amp=0.035, freq=10)
        c.cone(w + d * 0.02, w + d * 0.16, cuff * 0.98, cuff)
        c.group(COAT, amp=0.02, freq=4)
        c.cone(w + d * 0.14, s, cuff * 0.98, cuff * 1.55)


def match(c: Clay, tail, tip, r=0.022, burnt=True):
    c.group(WOOD)
    c.cone(tail, tip, r)
    c.group(HEADRED)
    t, h = np.array(tail, float), np.array(tip, float)
    d = (h - t) / np.linalg.norm(h - t)
    c.cone(h - d * 0.03, h + d * 0.05, r * 1.75, r * 1.6)
