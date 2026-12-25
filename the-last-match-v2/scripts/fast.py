"""The still painter's brushwork, planned in compiled code at half size, so a drawing takes
seconds. As in paint-on-glass animation, every drawing goes over the one before, and only
what changed is painted again."""
from __future__ import annotations

import math
import time

import numpy as np
from numba import njit
from PIL import Image
from scipy.ndimage import gaussian_filter, sobel
from skimage.color import rgb2lab

from painter import DRY, Painter


@njit(cache=True)
def follow(soft, aim, err, ang, regions, pal, g, d, thresh, nmax, seed, jitter):
    """Strokes along the form from the worst spot of every cell. Sizes are in planning pixels."""
    np.random.seed(seed)
    H, W = err.shape
    cap = (H // g + 1) * (W // g + 1)
    path = np.zeros((cap, 2 * nmax + 1, 2), np.float32)
    size, colour = np.zeros(cap, np.int32), np.zeros(cap, np.int32)
    n = 0
    for y in range(0, H, g):
        for x in range(0, W, g):
            top, total, cnt, by, bx, best = 0.0, 0.0, 0, y, x, -1.0
            for j in range(y, min(y + g, H)):
                for i in range(x, min(x + g, W)):
                    e = err[j, i]
                    total += e
                    cnt += 1
                    top = max(top, e)
                    v = e + np.random.random() * 2
                    if v > best and e > 0:
                        best, by, bx = v, j, i
            if total / cnt < thresh * 0.6 and top < thresh * 1.6:
                continue
            L = aim[by, bx, 0] + np.random.normal() * jitter
            A = aim[by, bx, 1] + np.random.normal() * jitter * 0.5
            B = aim[by, bx, 2] + np.random.normal() * jitter * 0.5
            c, dist = 0, 1e18
            for p in range(len(pal)):
                q = (pal[p, 0] - L) ** 2 + (pal[p, 1] - A) ** 2 + (pal[p, 2] - B) ** 2
                if q < dist:
                    c, dist = p, q
            side = np.zeros((2, nmax, 2), np.float32)
            got = [0, 0]
            for s in range(2):
                fx, fy, px, py, first = float(bx), float(by), 0.0, 0.0, True
                for k in range(nmax):
                    a = ang[int(fy), int(fx)]
                    dx, dy = math.cos(a), math.sin(a)
                    if first:
                        if s == 1:
                            dx, dy = -dx, -dy
                    else:
                        if dx * px + dy * py < 0:
                            dx, dy = -dx, -dy
                        dx, dy = 0.6 * dx + 0.4 * px, 0.6 * dy + 0.4 * py
                    first = False
                    fx, fy = fx + dx * d * 0.5, fy + dy * d * 0.5
                    if not (1 <= fx < W - 1 and 1 <= fy < H - 1):
                        break
                    yy, xx = int(fy), int(fx)
                    if regions[yy, xx] != regions[by, bx]:
                        break
                    q = 0.0
                    for z in range(3):
                        q += (soft[yy, xx, z] - soft[by, bx, z]) ** 2
                    if math.sqrt(q) > max(thresh * 1.1, 5.0):
                        break
                    side[s, k, 0], side[s, k, 1] = fx, fy
                    got[s] = k + 1
                    px, py = dx, dy
            m = 0
            for k in range(got[1] - 1, -1, -1):
                path[n, m] = side[1, k]
                m += 1
            path[n, m, 0], path[n, m, 1] = bx, by
            m += 1
            for k in range(got[0]):
                path[n, m] = side[0, k]
                m += 1
            if m < 2:
                a = ang[by, bx]
                path[n, 0, 0], path[n, 0, 1] = bx - math.cos(a) * d * 0.18, by - math.sin(a) * d * 0.18
                path[n, 1, 0], path[n, 1, 1] = bx + math.cos(a) * d * 0.18, by + math.sin(a) * d * 0.18
                m = 2
            size[n], colour[n] = m, c
            n += 1
    return path[:n], size[:n], colour[:n]


def blur(a, s):
    return gaussian_filter(a, (s, s, 0) if a.ndim == 3 else s, mode="nearest", truncate=3.0)


class Fast(Painter):
    """Coordinates of references and masks are planning pixels; brushes and strokes are canvas pixels."""

    def __init__(self, studio, W, H, w, h, seed=7):
        super().__init__(studio, W, H, seed)
        self.w, self.h, self.k = w, h, W / w

    def look(self, name="look"):
        path = self.s.dir / f"{name}.png"
        self.s.send({"op": "capture", "out": str(path), "max_edge": self.w})
        return np.asarray(Image.open(path).convert("RGB"), np.float32) / 255.0

    def fast_pass(self, ref, pal, d, brush="filbert", thresh=5.0, soften=0.28, normal=None, regions=None, mask=None, angle=None,
                  correct=0.0, jitter=1.2, density=0.62, nmax=7, taper=0.45, name="pass"):
        d2 = d / self.k
        canvas = self.look()
        s = max(d2 * soften, 0.6)
        soft, have = (rgb2lab(np.clip(blur(a, s), 0, 1)).astype(np.float32) for a in (ref, canvas))
        err = np.sqrt(((soft - have) ** 2).sum(-1))
        if mask is not None:
            err = err * mask
        if not (err > thresh * 0.6).any():
            return 0
        sg = max(d2 * 0.30, 1.6)
        ang, edge = self.flow(soft, normal, sg)
        if angle is not None:
            _, edge = self.flow(soft, None, sg)
            where = angle[1] & (edge < np.quantile(edge[angle[1]][::17], 0.80) if angle[1].any() else False)
            ang = np.where(where, angle[0], ang)
        path, size, colour = follow(soft, (soft + correct * (soft - have)).astype(np.float32), err.astype(np.float32), ang.astype(np.float32),
                                    np.ascontiguousarray(regions, dtype=np.int32), pal.lab.astype(np.float32),
                                    max(int(d2 * density), 2), d2, thresh, nmax, int(self.rng.integers(1 << 30)), jitter)
        path = path * self.k + self.k / 2
        ev = []
        for p in np.argsort(pal.lab[:, 0]):
            for i, j in enumerate(np.nonzero(colour == p)[0]):
                if i % 25 == 0:
                    ev += self.load(brush, int(p), pal)
                n = int(size[j])
                q = [0.92 - taper * abs(2 * k / max(n - 1, 1) - 1) ** 2 for k in range(n)]
                ev.append(self.stroke(brush, [tuple(v) for v in path[j, :n]], d * self.rng.uniform(0.85, 1.15), q, 0.0, 1.0, name))
        self.s.apply(ev + [DRY])
        return len(size)

    def grow(self, strands, avoid):
        """The path of every hair, stopping at whatever stands in front, and the area they cover."""
        out, area = [], np.zeros((self.h, self.w), bool)
        for (x, y, a, L, c, d, lift) in strands:
            pts, px, py = [], x, y
            for i in range(6):
                u, v = int(min(max(px / self.k, 0), self.w - 1)), int(min(max(py / self.k, 0), self.h - 1))
                if avoid[v, u]:
                    break
                area[v, u] = True
                pts.append((min(max(px, 1), self.W - 2), min(max(py, 1), self.H - 2)))
                px, py = px + math.cos(a) * L / 5, py + math.sin(a) * L / 5
                a += c / 5
            if len(pts) > 1:
                out.append((x, y, pts, d, lift))
        return out, area

    def strands(self, lab, pal, grown, where, name):
        """Hairs with fixed roots: a hair is painted again only when it stands where something changed."""
        marks = {}
        for x, y, pts, d, lift in grown:
            if not any(where[int(q / self.k), int(p / self.k)] for p, q in pts):
                continue
            colour = lab[min(int(y / self.k), self.h - 1), min(int(x / self.k), self.w - 1)] + np.array([lift, 0, 0])
            marks.setdefault(pal.nearest(colour), []).append((pts, d))
        ev = []
        for p in np.argsort(pal.lab[:, 0]):
            for i, (pts, d) in enumerate(marks.get(int(p), ())):
                if i % 60 == 0:
                    ev += self.load("round", int(p), pal)
                ev.append(self.stroke("round", pts, d, [0.65, 0.8, 0.7, 0.5, 0.3, 0.08][-len(pts):], 0, 1, name))
        if ev:
            self.s.apply(ev + [DRY])
        return sum(map(len, marks.values()))
