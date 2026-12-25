"""The three key stills: modelled, lit and coloured as references for painting."""
from __future__ import annotations

import math
import sys
import numpy as np
from PIL import Image
from scipy.ndimage import gaussian_filter, zoom

import hand
from forms import *
from maquette import UNION, Camera, Clay, render, rot

FIRE = np.array([1.0, 0.44, 0.13])
SKY = np.array([0.20, 0.42, 0.80])

ALBEDO = {
    SKIN: (0.62, 0.38, 0.27), EYE: (0.72, 0.70, 0.66), BEARD: (0.24, 0.13, 0.075), FUR: (0.50, 0.41, 0.32),
    COAT: (0.20, 0.19, 0.17), GLOVE: (0.40, 0.185, 0.075), BOXCARD: (0.58, 0.10, 0.055), TRAY: (0.74, 0.62, 0.44),
    STRIKER: (0.12, 0.075, 0.06), WOOD: (0.95, 0.72, 0.38), HEADRED: (0.80, 0.045, 0.025), BROW: (0.12, 0.065, 0.04),
    ROCK: (0.17, 0.18, 0.20), SNOW: (0.85, 0.88, 0.92), LIP: (0.30, 0.11, 0.08), LID: (0.55, 0.32, 0.23),
    WOOL: (0.36, 0.085, 0.06),
}


def fbm(W, H, cell, seed, octaves=5, stretch=(1, 1)):
    rng = np.random.default_rng(seed)
    out, a, tot = np.zeros((H, W)), 1.0, 0.0
    for o in range(octaves):
        cx, cy = cell * stretch[0] / 2 ** o, cell * stretch[1] / 2 ** o
        g = rng.random((int(H / cy) + 4, int(W / cx) + 4))
        z = zoom(g, (cy, cx), order=3) if min(cx, cy) > 1.5 else rng.random((H, W))
        out += a * z[:H, :W]
        tot += a
        a *= 0.5
    return out / tot


def albedo(b):
    m = b["mat"]
    A = np.zeros((*m.shape, 3))
    for k, v in ALBEDO.items():
        A[m == k] = v
    return A


def grade(lin, exposure=1.0):
    """Film-like shoulder. Bright fire turns from orange through yellow to cream."""
    x = np.maximum(lin * exposure, 0)
    lum = x.max(axis=-1, keepdims=True)
    x = x + np.maximum(lum - 0.75, 0) * np.array([0.0, 0.30, 0.16])
    return np.clip(1 - np.exp(-x), 0, 1) ** (1 / 2.2)


def flame(W, H, base, height, lean=0.0, wob=0.0):
    """Linear colour and coverage of a match flame. base is the wick in pixels."""
    y, x = np.mgrid[0:H, 0:W].astype(float)
    t = (base[1] + height * 0.10 - y) / (height * 1.10)
    bend = lean * height * np.clip(t, 0, 1.2) ** 1.8 + wob * height * 0.05 * np.sin(t * 5)
    s = np.clip(t, 1e-4, 1)
    half = height * 0.185 * np.sin(np.pi * s ** 0.62) ** 0.85 * (1 - 0.35 * s)
    d = np.abs(x - base[0] - bend) / np.maximum(half, 1e-3)
    inside = (t > 0) & (t < 1)
    cover = np.where(inside, np.clip((1.0 - d) * half / 2.0, 0, 1), 0)
    heart = np.clip(1.25 - d, 0, 1) * np.clip(1.5 - np.abs(t - 0.42) * 2.0, 0, 1)
    col = np.array([1.0, 0.36, 0.05]) * 2.2 + heart[..., None] * np.array([2.2, 2.8, 1.35])
    root = np.clip(1 - t / 0.16, 0, 1)[..., None] * inside[..., None]
    col = col * (1 - root * 0.75) + root * 0.75 * np.array([0.25, 0.35, 0.9])
    return col, cover


def glow(W, H, at, radius, power):
    y, x = np.mgrid[0:H, 0:W].astype(float)
    r2 = ((x - at[0]) ** 2 + (y - at[1]) ** 2) / radius ** 2
    return (power / (1 + r2 * 3.0) ** 1.6)[..., None] * np.array([1.0, 0.40, 0.11])


def light_up(b, amb, warm_gain=1.0, rim=0.5, fire=FIRE):
    warm = b["warm"][..., None] * fire * warm_gain
    cold = (b["cool"] * amb + b["rim"] * rim)[..., None] * SKY
    return albedo(b) * (warm + cold)


# ------------------------------------------------------------------- shot 4
GRIP = dict(to=(0.12, 0.95, 0.12), back=(0.45, 0.05, 0.85),
            pinch=dict(index=(44, 66, 25), middle=(36, 50, 24), ring=(29, 42, 20), little=(14, 34, 18), gap=0.17, fan=7.5))


CUP = dict(to=(0.05, 0.98, 0.10), back=(-0.80, 0.0, -0.60),
           bends={k: (10, 22, 14) for k in ("index", "middle", "ring", "little")})


def face(W=960, H=540, power=1.5, gust=0.0, pose=None, check=False, squint=0.05, brow=1.1, turn=(0, 0, 0), drop=0.0,
         shake=(0, 0), cup=None, close=0.0, ambient=0.020, reach=1.0):
    """turn: extra yaw, pitch, roll. shake: the match hand. cup: where the sheltering left palm is. close: tighter framing."""
    c = Clay()
    R, T = rot(yaw=-36 + turn[0], pitch=6 + turn[1], roll=-4 + turn[2]), np.array([0.18, 0.12 - drop, 0])
    head(c, R, T, squint=squint, brow=brow)
    c.frame()
    tip = np.array([-1.02 + shake[0], -0.47 + shake[1], 1.25])
    tail = tip + np.array([0.11, -0.60, 0.07])
    pinch = tip + np.array([0.09, -0.47, 0.055])
    match(c, tail, tip, r=0.020)
    o = dict(GRIP, **(pose or {}))
    hand.place(c, hand.pinch(**o["pinch"]), pinch, o["to"], o["back"], S=0.80, sleeve=(-2.2, -4.5, 1.0))
    if cup is not None:
        f = {k: hand.finger(k, v, 1.0) for k, v in CUP["bends"].items()}
        th = hand.thumb_to((-0.55, 0.95, -0.30), base_dir=(-0.75, 0.62, -0.20))
        hand.place(c, (f, th, np.array([0.0, 0.75, -0.15])), cup, CUP["to"], CUP["back"], S=0.80, left=True, sleeve=(cup[0] - 0.35, -4.4, 0.9))
    k = close
    cam = Camera((0, -0.10, 6.5), (-0.40 - 0.16 * k, -0.16 - 0.10 * k, 0), 24.5 - 5.0 * k, roll=-1.5)
    wick = tip + np.array([0, 0.06, 0])
    lamp = tip + np.array([-0.02 + 0.20 * gust * reach, 0.05 + 0.22 * reach, 0.05])
    if check:
        return hand.count(c, cam, enough=90, shown=lambda q: (q["warm"] > 0.12) | (q["cool"] > 0.50), lamp=lamp)
    b = render(c, cam, W, H, lamp, power, sky=(0.75, 0.45, -0.55), soft=6, far=16)
    lin = light_up(b, ambient, rim=0.62)
    skin = b["mat"] == SKIN
    lin[skin] += albedo(b)[skin] * 0.045 * min(power / 1.5, 1.1) * FIRE        # light thrown back by the fur and the hand
    g = b["mat"] == GLOVE
    lin[g] += albedo(b)[g] * (b["cool"][g] ** 2 * 0.17 * min(power / 1.5, 1.3))[:, None] * FIRE
    # Irises look at the flame.
    eye = b["mat"] == EYE
    for s in (-1, 1):
        centre = R @ np.array([s * 0.245, 0.03, 0.555]) + T
        look = lamp - centre
        look = R @ np.array([0, 0, 1.0]) * 0.55 + look / np.linalg.norm(look) * 0.45
        look /= np.linalg.norm(look)
        v = b["pos"] - centre
        n = np.linalg.norm(v, axis=-1)
        near = eye & (n < 0.15)
        ang = np.arccos(np.clip((v @ look) / np.maximum(n, 1e-6), -1, 1))
        lin[near & (ang < 0.50)] *= np.array([0.42, 0.30, 0.22])
        lin[near & (ang < 0.24)] *= 0.12
        lin[near & (ang > 0.44) & (ang < 0.54)] *= 0.45
    bg = np.zeros((H, W, 3)) + np.array([0.006, 0.015, 0.032])
    bg *= (0.55 + 0.9 * fbm(W, H, H / 2.2, 4, stretch=(2.2, 1)))[..., None]
    lin = np.where((b["mat"] < 0)[..., None], bg, lin)
    fx, fy, _ = cam.project(wick, W, H)
    size = H * 0.215 * 24.5 / (24.5 - 5.0 * k)
    # Lit snow in the air: it replaces the blue instead of adding to it, or the glow turns mauve.
    g = glow(W, H, (fx, fy - size * 0.45 * reach), H * 0.40, min(power / 1.5, 1.15))[..., :1]
    behind = (b["mat"] < 0)[..., None]
    lin = lin * (1 - g * np.where(behind, 0.85, 0.0)) + g * np.where(behind, 1.0, 0.25) * np.array([0.30, 0.095, 0.018])
    col, cov = flame(W, H, (fx, fy), size, lean=0.05 + gust, wob=0.3)
    ref = lin * (1 - cov[..., None]) + col * cov[..., None]
    irises = []
    for s in (-1, 1):
        centre = R @ np.array([s * 0.245, 0.03, 0.555]) + T
        look = lamp - centre
        look = R @ np.array([0, 0, 1.0]) * 0.55 + look / np.linalg.norm(look) * 0.45
        q = cam.project(centre + look / np.linalg.norm(look) * 0.118, W, H)
        irises.append(q[:2])
    b.update(irises=np.array(irises), img=grade(ref, 1.35), img_unlit=grade(lin, 1.35), flame=cov, wick=(fx, fy, size))
    return b


# ------------------------------------------------------------------- shot 2
HANDS = dict(left_at=(-0.20, -0.17, 0.02), left_to=(0.02, 0.10, -1.0), left_back=(-0.15, -0.95, -0.1), thumb_at=(-0.33, 0.25, 0.12),
             left_base=(-0.75, 0.55, -0.35), left_pole=(-1, 0.4, -0.3),
             right_to=(-0.45, -0.40, -0.80), right_back=(0.70, 0.60, -0.30),
             pinch=dict(index=(30, 52, 24), middle=(52, 62, 30), ring=(56, 58, 28), little=(56, 50, 26), fan=2.2))


BOX = rot(yaw=-10, roll=-4)


def hands(W=960, H=540, pose=None, check=False, out=0.82, grip=None, strike=None, fire=0.0, box=(0, 0, 0), roll_match=0.0):
    """out: how far the tray is open. grip: where the right hand pinches. strike: (head, tail direction) of a held match."""
    c = Clay()
    R, B = BOX, np.array(box, float)
    c.frame(R, B)
    c.group(BOXCARD)
    c.box((0, 0, 0), (0.60, 0.155, 0.36), 0.012)
    c.box((0, 0.005, 0), (0.9, 0.130, 0.335), 0.008, op=CUT)
    c.group(STRIKER)
    c.box((0, 0, 0.358), (0.585, 0.105, 0.008), 0.003)
    c.group(TRAY)
    c.box((out, -0.005, 0), (0.58, 0.122, 0.325), 0.010)
    c.box((out, 0.045, 0), (0.555, 0.135, 0.300), 0.006, op=CUT)
    if strike is None:
        match(c, (out - 0.52, -0.062, 0.10 + roll_match), (out + 0.34, -0.050, -0.05 + roll_match), r=0.031)
    else:
        tip, d = R @ np.array(strike[0], float) + B, R @ hand.unit(strike[1])
        grip = tip + d * 0.62
        c.frame()
        match(c, tip + d * 0.80, tip, r=0.027)
    o = dict(HANDS, **(pose or {}))
    at = np.array(o["left_at"]) + B
    lp = hand.cradle(at, o["left_to"], o["left_back"], np.array(o["thumb_at"]) + B, S=1.06, base_dir=o["left_base"], pole=o["left_pole"])
    hand.place(c, lp, at, o["left_to"], o["left_back"], S=1.06, left=True, sleeve=(-1.5, -1.5, 3.4))
    hand.place(c, hand.pinch(**o["pinch"]), (out + 0.44, 0.20, -0.06) if grip is None else grip, o["right_to"], o["right_back"], S=1.02,
               sleeve=(4.0, 0.5, 2.9))
    cam = Camera((0.36, 3.6, 3.9), (0.46, 0.02, 0.14), 27.5, roll=2)
    if strike is not None:
        cam = Camera((0.55, 2.7, 4.6), (0.50, 0.10, 0.25), 25, roll=-2)
    if check:
        return hand.count(c, cam)
    b = render(c, cam, W, H, (-2.6, 3.3, 0.5), 10.5, sky=(0.7, 0.55, -0.8), soft=5, far=16)
    dim = 1 - 0.45 * min(fire, 1.0)                                          # the eye closes down when the match flares
    lin = light_up(b, 0.115 * dim, warm_gain=dim, rim=0.5 * dim, fire=np.array([0.82, 0.88, 0.95]))
    if strike is not None:
        lamp = tip + np.array([-0.02, 0.24, 0.06])
        fx, fy, _ = cam.project(tip + np.array([0, 0.04, 0]), W, H)
        b["wick"] = (fx, fy, H * 0.20)
        if fire > 0:
            w = render(c, cam, W, H, lamp, 0.62 * fire, sky=(0.7, 0.55, -0.8), soft=6, far=16)["warm"]
            lin += albedo(b) * w[..., None] * FIRE
    # The label: a small sun on a cream panel, already a promise of fire.
    P = (b["pos"] - B) @ R
    top = (b["mat"] == BOXCARD) & (P[..., 1] > 0.150)
    lx, lz = P[..., 0], P[..., 2]
    panel = top & (np.abs(lx) < 0.50) & (np.abs(lz) < 0.27)
    k = np.array([0.74, 0.62, 0.42]) / np.array(ALBEDO[BOXCARD])
    lin[panel] *= k
    rr, th = np.hypot(lx - 0.18, lz + 0.0), np.arctan2(lz, lx - 0.18)
    sun = panel & ((rr < 0.095) | ((rr < 0.215) & (rr > 0.125) & (np.cos(th * 10) > 0.35)))
    lin[sun] *= np.array([0.60, 0.13, 0.07]) / np.array([0.74, 0.62, 0.42])
    # Frost and snow settle on what faces up.
    n = fbm(W, H, H / 14, 8)
    frost = ((b["mat"] == FUR) | (b["mat"] == COAT)) & (b["normal"][..., 1] + n * 0.7 > 1.30)
    lin[frost] = lin[frost] * 0.4 + (b["cool"][frost] * 0.16 + b["warm"][frost] * 0.25)[..., None] * np.array([0.7, 0.85, 1.0])
    y, x = np.mgrid[0:H, 0:W] / H
    f = fbm(W, H, H / 2.5, 12, stretch=(2.0, 0.8))
    bg = (0.012 + 0.060 * np.clip(f * 1.7 - 0.5, 0, 1) * (1.15 - y * 0.75))[..., None] * np.array([0.42, 0.72, 1.0])
    lin = np.where((b["mat"] < 0)[..., None], bg, lin)
    if fire > 0:
        g = glow(W, H, (fx, fy - H * 0.08), H * 0.36, min(fire, 1.2))[..., :1]
        behind = (b["mat"] < 0)[..., None]
        lin = lin * (1 - g * np.where(behind, 0.7, 0.0)) + g * np.where(behind, 0.8, 0.12) * np.array([0.30, 0.095, 0.018])
    b.update(img=grade(lin, 1.55), flame=None)
    return b


# --------------------------------------------------------------- shots 1, 6
def wide(W=960, H=540, power=0.20, lit=True, bob=0.0, nod=0.0, win=None):
    c = Clay()
    c.group(SNOW, amp=0.10, freq=0.55)
    c.half((0, -1.0, 0), (-0.05, 1, 0.03), op=UNION)
    c.ell((-6.5, -1.6, -2.0), (5.5, 1.1, 3.0), k=0.8)
    c.ell((4.5, -1.35, 2.2), (4.6, 0.75, 1.5), k=0.8)
    c.group(ROCK, amp=0.085, freq=1.9)
    rng = np.random.default_rng(6)
    slabs = [((6.9, 1.6, -2.2), (2.7, 4.4, 2.2)), ((4.9, 0.2, -3.2), (1.5, 2.2, 1.1)), ((4.6, 3.9, -1.9), (2.5, 0.75, 1.9)),
             ((3.5, 4.9, -2.1), (2.4, 0.60, 1.7)), ((2.5, 5.9, -2.4), (2.2, 0.62, 1.6)), ((5.6, 2.6, -1.3), (1.5, 0.60, 1.5)),
             ((5.3, 1.35, -1.9), (0.9, 0.9, 1.0)), ((7.0, 0.3, 0.2), (1.5, 1.5, 0.9)), ((6.0, 4.9, -0.6), (1.7, 0.7, 1.3)),
             ((4.7, -0.5, -2.5), (0.8, 0.7, 0.7)), ((3.4, 3.35, -1.6), (0.8, 0.45, 1.0)), ((8.0, 2.9, 0.1), (1.6, 0.8, 1.1))]
    for i, (p, h) in enumerate(slabs):
        c.group(ROCK, amp=0.085, freq=1.9)
        c.box(p, h, 0.05, R=rot(yaw=rng.uniform(-38, 10), pitch=rng.uniform(-8, 8), roll=-15 + rng.uniform(-6, 6)), k=0.10)
    c.group(ROCK, amp=0.12, freq=1.6)
    c.box((0.6, -0.95, -1.7), (0.75, 0.55, 0.6), 0.15, R=rot(yaw=30, roll=12))
    c.box((-3.6, -1.1, 1.6), (0.7, 0.42, 0.5), 0.12, R=rot(yaw=-20, roll=-10))
    # The explorer: the same head as in the close-up, crouched over the match.
    F, Q = np.array([2.20, -1.05, -0.30]), rot(yaw=-52)
    c.frame(Q, F, 0.95)
    c.group(COAT, amp=0.012, freq=6)
    c.ell((0, 0.52 + bob * 0.6, -0.26), (0.46 + bob * 0.3, 0.58 + bob * 0.5, 0.42), R=rot(pitch=14))
    c.ell((0, 0.18, -0.20), (0.52, 0.26, 0.48), k=0.2)
    for s in (-1, 1):
        c.group(COAT, amp=0.012, freq=6)
        c.chain([(s * 0.24, 0.16, -0.1), (s * 0.30, 0.50, 0.34), (s * 0.26, 0.05, 0.42)], [0.20, 0.155, 0.11], k=0.06)
        c.cone((s * 0.26, 0.05, 0.40), (s * 0.27, 0.05, 0.60), 0.10, 0.085, k=0.05)
        c.group(COAT, amp=0.012, freq=6)
        c.chain([(s * 0.40, 0.84, -0.16), (s * 0.50, 0.52, 0.10), (s * 0.13, 0.66, 0.50)], [0.165, 0.13, 0.095], k=0.06)
        c.group(GLOVE)
        c.ell((s * 0.075, 0.69, 0.56), (0.075, 0.09, 0.08))
    head(c, Q @ rot(pitch=14 + nod), F + Q @ np.array([0, 1.12 + bob, 0.02 + bob]) * 0.95, S=0.315, squint=0.1, brow=1, coat=False)
    c.frame(Q, F, 0.95)
    lamp = c.world((0.0, 0.86, 0.66))
    cam = Camera((0, 0.75, 11.5), (0.15, 1.55, 0), 36)
    b = render(c, cam, W, H, lamp, power if lit else 0.0, sky=(-0.75, 0.75, -0.15), soft=5, far=60, win=win)
    m, nrm = b["mat"], b["normal"]
    A = albedo(b)
    n = fbm(W, H, H / 9, 21)
    lying = (m == ROCK) & (nrm[..., 1] + (n - 0.5) * 1.1 > 0.50)
    A[lying] = ALBEDO[SNOW]
    dust = (m == COAT) & (nrm[..., 1] + (n - 0.5) * 0.8 > 0.72)
    A[dust] = np.array(ALBEDO[SNOW]) * 0.8
    strata = (m == ROCK) & ~lying
    A[strata] *= (0.55 + 0.9 * fbm(W, H, H / 5, 33, stretch=(0.6, 2.0)))[strata][..., None]
    lin = A * (b["warm"][..., None] * FIRE * 1.0 + (b["cool"] * 0.125 + b["rim"] * 0.8)[..., None] * SKY)
    # Storm sky and three ranges fading into it.
    y, x = np.mgrid[0:H, 0:W].astype(float)
    y, x = y / H, x / H
    f = fbm(W, H, H / 2.0, 41, stretch=(2.4, 0.9))
    sky = 0.028 + 0.17 * np.clip(y / 0.72, 0, 1) ** 1.6 + 0.13 * (f - 0.5)
    sky *= 1.12 - 0.35 * np.clip((x - 0.6) / 1.1, 0, 1)
    air = sky[..., None] * np.array([0.30, 0.62, 1.0])
    out = air.copy()
    zone, course = np.zeros((H, W), int), np.zeros((H, W))
    ranges = [(0.60, 0.62, [(0.18, 0.62, .34), (0.79, 1.0, .46), (1.32, 0.60, .40)], 5),
              (0.655, 0.44, [(-0.02, 0.80, .36), (0.45, 0.62, .30), (1.05, 0.58, .34)], 9)]
    for i, (base, dark, peaks, seed) in enumerate(ranges):
        xs, best = np.arange(W) / H, np.full(W, -1.0)
        owner = np.zeros(W, int)
        for j, (px, h, w) in enumerate(peaks):
            v = h * (1 - np.abs(xs - px) / w)
            owner = np.where(v > best, j, owner)
            best = np.maximum(best, v)
        rough = (fbm(W, 8, H / 11, seed + 50)[3] - 0.5) * 0.16 + (fbm(W, 8, H / 40, seed + 51)[3] - 0.5) * 0.05
        top = base - 0.31 * (np.maximum(best, 0.0) + rough)
        mask = np.clip((y - top[None, :]) * H / 1.5, 0, 1)
        P = np.array(peaks)[owner]
        px, py = P[:, 0][None, :], (base - 0.31 * P[:, 1])[None, :] - 0.03
        wob = (fbm(W, H, H / 9, seed + 70) - 0.5)
        th = np.arctan2(x - px + wob * 0.05, np.maximum(y - py, 0.004))       # spurs fan out below each summit
        spur = np.sin(th * 9.0 + seed + wob * 4.0) + 0.6 * np.sin(th * 21 + seed * 2 + wob * 6)
        lit_side = np.clip((spur * 0.55 + th * 1.1 + 0.10) * 2.6 + 0.5, 0, 1)
        tone = air * dark + lit_side[..., None] * (0.36 - 0.08 * i) * np.array([0.30, 0.52, 0.78])
        haze = np.clip((y - top[None, :] - 0.03) / 0.24, 0, 1)[..., None]
        tone = tone * (1 - haze * 0.75) + air * haze * 0.75 * 1.05
        out = out * (1 - mask[..., None]) + tone * mask[..., None]
        zone[mask > 0.5] = i + 1
        course = np.where(mask > 0.5, np.pi / 2 - th, course)
    fog = np.clip((b["depth"] - 11) / 40, 0, 0.92)[..., None]
    lin = np.where((m < 0)[..., None], out, lin * (1 - fog) + air * fog)
    fx, fy, z = cam.project(lamp, W, H)
    if lit:
        air_glow = glow(W, H, (fx, fy), H * 0.075, 0.30) + glow(W, H, (fx, fy), H * 0.30, 0.060)
        lin += air_glow * np.where(np.isin(m, (SNOW, ROCK)) | (m < 0), 1.0, 0.18)[..., None]
        col, cov = flame(W, H, (fx, fy + H * 0.012), H * 0.034, lean=0.15)
        lin = lin * (1 - cov[..., None]) + col * cov[..., None]
    m[(m < 0)] = -1 - zone[m < 0]
    b.update(course=course, img=grade(lin, 1.6), flame=None, wick=(fx, fy, H * 0.03))
    return b


if __name__ == "__main__":
    out, names = sys.argv[1], sys.argv[2:]
    for name in names:
        im = {"face": face, "hands": hands, "wide": wide}[name]()["img"]
        Image.fromarray((im * 255).astype("uint8")).save(f"{out}/ref_{name}.png")
