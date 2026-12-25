"""A small signed-distance "clay maquette" renderer.

It lights simple modelled forms with one match flame and a cold sky, so the
painter has honest anatomy, perspective and light to look at. Its pictures are
only ever a reference: every pixel of the film is painted in Pigment Studio.

World: x right, y up, z toward the viewer.
"""
from __future__ import annotations

import math
import numpy as np
from numba import njit, prange

ELL, CONE, BOX, RING, HALF, CYL = 0, 1, 2, 3, 4, 5
UNION, CUT, KEEP = 0, 1, 2


# ---------------------------------------------------------------- modelling
def rot(yaw=0.0, pitch=0.0, roll=0.0):
    """Degrees. Positive yaw turns a +z facing form to the viewer's right."""
    a, b, c = map(math.radians, (yaw, pitch, roll))
    ry = np.array([[math.cos(a), 0, math.sin(a)], [0, 1, 0], [-math.sin(a), 0, math.cos(a)]])
    rx = np.array([[1, 0, 0], [0, math.cos(b), -math.sin(b)], [0, math.sin(b), math.cos(b)]])
    rz = np.array([[math.cos(c), -math.sin(c), 0], [math.sin(c), math.cos(c), 0], [0, 0, 1]])
    return ry @ rx @ rz


class Clay:
    """Collects primitives. Consecutive ones in the same group melt together."""

    def __init__(self):
        self.rows, self.group_no, self.mat = [], -1, 0
        self.R, self.T, self.S = np.eye(3), np.zeros(3), 1.0
        self.amp = self.freq = 0.0

    def frame(self, R=None, T=(0, 0, 0), S=1.0):
        self.R = np.eye(3) if R is None else R
        self.T, self.S = np.array(T, float), S
        return self

    def group(self, mat, amp=0.0, freq=1.0):
        self.group_no += 1
        self.mat, self.amp, self.freq = mat, amp, freq
        return self

    def world(self, p):
        return self.R @ (np.array(p, float) * self.S) + self.T

    def add(self, kind, c, size, R=None, k=0.0, op=UNION):
        Rw = self.R @ (np.eye(3) if R is None else R)
        c = self.world(c)
        size = [s * self.S for s in size] + [0.0] * (4 - len(size))
        self.rows.append([kind, op, k * self.S, self.group_no, self.mat, self.amp * self.S,
                          self.freq / self.S, *size, *c, *Rw.T.flatten()])
        return self

    def ell(self, c, r, R=None, k=0.0, op=UNION):
        r = (r, r, r) if np.isscalar(r) else r
        return self.add(ELL, c, list(r), R, k, op)

    def box(self, c, half, r=0.02, R=None, k=0.0, op=UNION):
        return self.add(BOX, c, [*half, r], R, k, op)

    def ring(self, c, rx, ry, minor, R=None, k=0.0, op=UNION):
        return self.add(RING, c, [rx, ry, minor], R, k, op)

    def half(self, c, normal, k=0.0, op=CUT):
        """As a cut, this keeps the side the normal points to."""
        return self.add(HALF, c, [0], _basis(normal), k, op)

    def cone(self, a, b, ra, rb=None, k=0.0, op=UNION):
        a, b = np.array(a, float), np.array(b, float)
        L = np.linalg.norm(b - a)
        return self.add(CONE, a, [L, ra, ra if rb is None else rb], _basis(b - a), k, op)

    def chain(self, pts, radii, k=0.0):
        for i in range(len(pts) - 1):
            self.cone(pts[i], pts[i + 1], radii[i], radii[i + 1], k)
        return self

    def array(self):
        """Rows plus, for each group, a bounding ball and the index after its last row."""
        A = np.array(self.rows, dtype=np.float64)
        B = np.zeros((len(A), 5))
        g = A[:, 3]
        for i in range(len(A)):
            if i and g[i] == g[i - 1]:
                continue
            idx = np.nonzero(g == g[i])[0]
            solid = [j for j in idx if A[j, 1] == UNION]
            reach = {ELL: lambda s: max(s[:3]), CONE: lambda s: s[0] + max(s[1:3]), BOX: lambda s: math.hypot(*s[:3]),
                     RING: lambda s: max(s[:2]) + s[2], HALF: lambda s: 1e6, CYL: lambda s: math.hypot(s[0], s[1])}
            mid = np.mean([A[j, 11:14] for j in solid], axis=0)
            R = max(np.linalg.norm(A[j, 11:14] - mid) + reach[int(A[j, 0])](A[j, 7:11]) + A[j, 2] for j in solid)
            B[i] = [*mid, R + 2 * A[i, 5], idx[-1] + 1]
        return np.hstack([A, B])


def _basis(y):
    y = np.array(y, float)
    y /= np.linalg.norm(y)
    h = np.array([1.0, 0, 0]) if abs(y[0]) < 0.8 else np.array([0, 0, 1.0])
    z = np.cross(h, y)
    z /= np.linalg.norm(z)
    return np.stack([np.cross(y, z), y, z], axis=1)


# ---------------------------------------------------------------- distance
@njit(fastmath=True, cache=True)
def _hash(i, j, k):
    n = (i * 73856093) ^ (j * 19349663) ^ (k * 83492791)
    n = (n ^ (n >> 13)) * 1274126177
    return ((n ^ (n >> 16)) & 0xFFFF) / 65535.0


@njit(fastmath=True, cache=True)
def _noise(x, y, z):
    i, j, k = math.floor(x), math.floor(y), math.floor(z)
    fx, fy, fz = x - i, y - j, z - k
    fx, fy, fz = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy), fz * fz * (3 - 2 * fz)
    s = 0.0
    for a in range(2):
        for b in range(2):
            for c in range(2):
                w = (fx if a else 1 - fx) * (fy if b else 1 - fy) * (fz if c else 1 - fz)
                s += w * _hash(int(i) + a, int(j) + b, int(k) + c)
    return s * 2 - 1


@njit(fastmath=True, cache=True)
def _prim(P, x, y, z):
    kind = int(P[0])
    a, b, c, d = P[7], P[8], P[9], P[10]
    dx, dy, dz = x - P[11], y - P[12], z - P[13]
    px = P[14] * dx + P[15] * dy + P[16] * dz
    py = P[17] * dx + P[18] * dy + P[19] * dz
    pz = P[20] * dx + P[21] * dy + P[22] * dz
    if kind == 0:
        k0 = math.sqrt((px / a) ** 2 + (py / b) ** 2 + (pz / c) ** 2)
        k1 = math.sqrt((px / a ** 2) ** 2 + (py / b ** 2) ** 2 + (pz / c ** 2) ** 2)
        return k0 * (k0 - 1) / k1 if k1 > 1e-9 else -min(a, b, c)
    if kind == 1:
        qx = math.sqrt(px * px + pz * pz)
        bb = (b - c) / a
        if abs(bb) >= 1:
            return math.sqrt(qx * qx + py * py) - b
        aa = math.sqrt(1 - bb * bb)
        t = -bb * qx + aa * py
        if t < 0:
            return math.sqrt(qx * qx + py * py) - b
        if t > aa * a:
            return math.sqrt(qx * qx + (py - a) ** 2) - c
        return qx * aa + py * bb - b
    if kind == 2:
        ex, ey, ez = abs(px) - a + d, abs(py) - b + d, abs(pz) - c + d
        o = math.sqrt(max(ex, 0) ** 2 + max(ey, 0) ** 2 + max(ez, 0) ** 2)
        return o + min(max(ex, ey, ez), 0) - d
    if kind == 3:
        k0 = math.sqrt((px / a) ** 2 + (py / b) ** 2)
        k1 = math.sqrt((px / a ** 2) ** 2 + (py / b ** 2) ** 2)
        e = k0 * (k0 - 1) / k1 if k1 > 1e-9 else -min(a, b)
        return math.sqrt(e * e + pz * pz) - c
    if kind == 4:
        return py
    e, f = math.sqrt(px * px + pz * pz) - a, abs(py) - b
    return math.sqrt(max(e, 0) ** 2 + max(f, 0) ** 2) + min(max(e, f), 0)


@njit(fastmath=True, cache=True)
def _close(d, P, x, y, z):
    amp = P[5]
    if amp > 0 and d < amp * 3:
        f = P[6]
        d += amp * (_noise(x * f, y * f, z * f) + 0.5 * _noise(x * f * 2.1, y * f * 2.1, z * f * 2.1))
    return d


@njit(fastmath=True, cache=True)
def scene(A, x, y, z):
    best, mat = 1e9, 0
    d, g, last = 1e9, -1, 0
    i, N = 0, A.shape[0]
    while i < N:
        P = A[i]
        if int(P[3]) != g:
            if g >= 0:
                d = _close(d, A[last], x, y, z)
                if d < best:
                    best, mat = d, int(A[last][4])
                g = -1
            far = math.sqrt((x - P[23]) ** 2 + (y - P[24]) ** 2 + (z - P[25]) ** 2) - P[26]
            if far > best and far > 0:                     # the whole form is further than what we have
                i = int(P[27])
                continue
            g, d = int(P[3]), 1e9
        e, k, op = _prim(P, x, y, z), P[2], int(P[1])
        if op == 0:
            h = max(k - abs(d - e), 0.0) / k if k > 0 else 0.0
            d = min(d, e) - h * h * k * 0.25
        elif op == 1:
            h = max(k - abs(d + e), 0.0) / k if k > 0 else 0.0
            d = max(d, -e) + h * h * k * 0.25
        else:
            h = max(k - abs(d - e), 0.0) / k if k > 0 else 0.0
            d = max(d, e) + h * h * k * 0.25
        last = i
        i += 1
    if g >= 0:
        d = _close(d, A[last], x, y, z)
        if d < best:
            best, mat = d, int(A[last][4])
    return best, mat


# ---------------------------------------------------------------- light
@njit(fastmath=True, cache=True)
def _shadow(A, x, y, z, lx, ly, lz, soft):
    dx, dy, dz = lx - x, ly - y, lz - z
    L = math.sqrt(dx * dx + dy * dy + dz * dz)
    dx, dy, dz = dx / L, dy / L, dz / L
    h = math.sin(x * 1271.7 + y * 3117.3 + z * 742.9) * 43758.5453
    h -= math.floor(h)                               # every point steps differently: grain, not contour rings
    t, res = 0.02 + 0.03 * h, 1.0
    for _ in range(56):
        if t > L - 0.05:
            break
        d, _m = scene(A, x + dx * t, y + dy * t, z + dz * t)
        if d < 0.0008:
            return 0.0
        res = min(res, soft * d / t)
        t += min(max(d * (0.45 + 0.5 * h), 0.012), 0.35)
    return res * res * (3 - 2 * res)


@njit(parallel=True, fastmath=True, cache=True)
def trace(A, W, H, cam, right, up, fwd, fov, light, sky, soft, far, win):
    """Returns warm, cool, rim, depth, material, normal and position buffers."""
    warm, cool, rim = np.zeros((H, W)), np.zeros((H, W)), np.zeros((H, W))
    depth, mats = np.full((H, W), 1e9), np.full((H, W), -1, np.int32)
    nrm, pos = np.zeros((H, W, 3)), np.zeros((H, W, 3))
    near = max(0.0, scene(A, cam[0], cam[1], cam[2])[0] * 0.9)      # nothing is closer than this
    for j in prange(win[1], win[3]):
        for i in range(win[0], win[2]):
            u, v = (i + 0.5 - W / 2) / H * 2 * fov, -(j + 0.5 - H / 2) / H * 2 * fov
            dx = fwd[0] + right[0] * u + up[0] * v
            dy = fwd[1] + right[1] * u + up[1] * v
            dz = fwd[2] + right[2] * u + up[2] * v
            L = math.sqrt(dx * dx + dy * dy + dz * dz)
            dx, dy, dz = dx / L, dy / L, dz / L
            t, hit, m = near, False, 0
            for _ in range(220):
                d, m = scene(A, cam[0] + dx * t, cam[1] + dy * t, cam[2] + dz * t)
                if d < 0.00055 * max(t, 1.0) + 0.0022 * max(t - 14.0, 0.0):
                    hit = True
                    break
                t += d * 0.8
                if t > far:
                    break
            if not hit:
                continue
            x, y, z = cam[0] + dx * t, cam[1] + dy * t, cam[2] + dz * t
            e = 0.0025
            nx = scene(A, x + e, y, z)[0] - scene(A, x - e, y, z)[0]
            ny = scene(A, x, y + e, z)[0] - scene(A, x, y - e, z)[0]
            nz = scene(A, x, y, z + e)[0] - scene(A, x, y, z - e)[0]
            L = math.sqrt(nx * nx + ny * ny + nz * nz) + 1e-12
            nx, ny, nz = nx / L, ny / L, nz / L
            depth[j, i], mats[j, i] = t, m
            nrm[j, i, 0], nrm[j, i, 1], nrm[j, i, 2] = nx, ny, nz
            pos[j, i, 0], pos[j, i, 1], pos[j, i, 2] = x, y, z
            ox, oy, oz = x + nx * 0.006, y + ny * 0.006, z + nz * 0.006
            ao, w = 0.0, 1.0
            for s in range(1, 6):
                h = 0.045 * s * s * 0.6
                ao += w * max(h - scene(A, x + nx * h, y + ny * h, z + nz * h)[0], 0) / h
                w *= 0.7
            ao = max(0.0, 1 - ao * 0.36)
            lx, ly, lz = light[0] - x, light[1] - y, light[2] - z
            r2 = lx * lx + ly * ly + lz * lz
            r = math.sqrt(r2)
            nl = (nx * lx + ny * ly + nz * lz) / r
            wrap = max(0.0, (nl + 0.12) / 1.12)
            if light[3] > 0 and wrap > 0:
                warm[j, i] = light[3] * wrap / (r2 + 0.06) * _shadow(A, ox, oy, oz, light[0], light[1], light[2], soft) * (0.4 + 0.6 * ao)
            s = nx * sky[0] + ny * sky[1] + nz * sky[2]
            cool[j, i] = (0.35 + 0.65 * max(0.0, 0.5 + 0.5 * s)) * ao
            f = 1 + (nx * dx + ny * dy + nz * dz)
            rim[j, i] = max(0.0, s) * max(f, 0.0) ** 2.2 * _shadow(A, ox, oy, oz, x + sky[0] * 6, y + sky[1] * 6, z + sky[2] * 6, 4.0)
    return warm, cool, rim, depth, mats, nrm, pos


class Camera:
    def __init__(self, eye, target, fov_deg, roll=0.0):
        self.eye = np.array(eye, float)
        f = np.array(target, float) - self.eye
        self.f = f / np.linalg.norm(f)
        r = np.cross(self.f, [0, 1, 0])
        r /= np.linalg.norm(r)
        u = np.cross(r, self.f)
        c, s = math.cos(math.radians(roll)), math.sin(math.radians(roll))
        self.r, self.u = r * c + u * s, u * c - r * s
        self.fov = math.tan(math.radians(fov_deg) / 2)

    def project(self, p, W, H):
        d = np.array(p, float) - self.eye
        z = d @ self.f
        return ((d @ self.r) / z / self.fov * H / 2 + W / 2, H / 2 - (d @ self.u) / z / self.fov * H / 2, z)


def render(clay, cam, W, H, light, power, sky=(0.5, 0.7, -0.5), soft=7.0, far=60.0, win=None):
    s = np.array(sky, float)
    s /= np.linalg.norm(s)
    out = trace(clay.array(), W, H, cam.eye, cam.r, cam.u, cam.f, cam.fov,
                np.array([*light, power], float), s, soft, far,
                np.array(win or (0, 0, W, H), np.int64))
    return dict(zip(("warm", "cool", "rim", "depth", "mat", "normal", "pos"), out))
