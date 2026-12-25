"""Paints a lit reference in Studio: a limited palette, large brushes before
small ones, strokes that follow the form, and a look at the canvas after every
pass to decide what the next one has to correct."""
from __future__ import annotations

import math
import time
import numpy as np
from PIL import Image
from scipy.cluster.vq import kmeans2
from scipy.ndimage import gaussian_filter, map_coordinates, sobel, zoom
from skimage.color import lab2rgb, rgb2lab

from studio import Studio, mix

DRY = {"type": "dry_canvas"}


def tohex(rgb):
    return "#%02x%02x%02x" % tuple(int(round(float(v) * 255)) for v in np.clip(rgb, 0, 1))


class Palette:
    def __init__(self, ref_lab, k, seed=1, weight=None, extra=()):
        rng = np.random.default_rng(seed)
        flat = ref_lab.reshape(-1, 3)
        w = None if weight is None else weight.ravel() / weight.sum()
        pick = flat[rng.choice(len(flat), 12000, p=w)]
        centres, _ = kmeans2(pick, k, seed=seed, minit="++", iter=25)
        rgb = [np.clip(lab2rgb(c[None, None])[0, 0], 0, 1) for c in centres] + [np.array(e) for e in extra]
        self.mixes = mix([tohex(c) for c in rgb])
        self.rgb = np.array([[int(m["painted"][i:i + 2], 16) / 255 for i in (1, 3, 5)] for m in self.mixes])
        self.lab = rgb2lab(self.rgb[None])[0]
        self.recipes = [m["recipe"] for m in self.mixes]
        self.worst = max(m["difference"] for m in self.mixes)

    def nearest(self, lab):
        return int(np.argmin(((self.lab - lab) ** 2).sum(1)))


class Painter:
    def __init__(self, studio: Studio, W, H, seed=7):
        self.s, self.W, self.H = studio, W, H
        self.rng = np.random.default_rng(seed)
        self.n = 0

    def look(self, name="look"):
        path = self.s.dir / f"{name}.png"
        self.s.send({"op": "capture", "out": str(path)})
        return np.asarray(Image.open(path).convert("RGB")) / 255.0

    def up(self, a, order=1):
        z = (self.H / a.shape[0], self.W / a.shape[1]) + (1,) * (a.ndim - 2)
        return zoom(a, z, order=order)

    def flow(self, lab, normal, sigma):
        """Direction of the brush: along edges, and around the form where it is smooth."""
        L = lab[..., 0] / 100
        gx, gy = sobel(gaussian_filter(L, sigma * 0.4), 1), sobel(gaussian_filter(L, sigma * 0.4), 0)
        a, b, c = (gaussian_filter(v, sigma) for v in (gx * gx, gy * gy, gx * gy))
        if normal is not None:                       # contours run square to the projected normal
            nx, ny = gaussian_filter(normal[..., 0], sigma), -gaussian_filter(normal[..., 1], sigma)
            a, b, c = a + 0.0006 * nx * nx, b + 0.0006 * ny * ny, c + 0.0006 * nx * ny
        return 0.5 * np.arctan2(2 * c, a - b) + math.pi / 2, np.sqrt((a - b) ** 2 + 4 * c * c)

    def ground(self, ref, brush="flat", d=190, pal=None, angle=0.15):
        """Cover the white canvas with broad wet strokes of roughly the right colour."""
        soft = rgb2lab(gaussian_filter(ref, (d * 0.3, d * 0.3, 0)))
        ev, step, last = [], d * 0.5, None
        for r, y in enumerate(np.arange(-d * 0.2, self.H + d * 0.3, step)):
            xs = np.arange(0, self.W + 1, 260)
            for x in xs:
                yy = float(np.clip(y + self.rng.normal(0, 8), 2, self.H - 3))
                p = pal.nearest(soft[int(yy), int(min(x + 130, self.W - 1))])
                if p != last:
                    ev += self.load(brush, p, pal)
                    last = p
                ev.append(self.stroke(brush, [(x - 60, yy), (x + 130, yy + 260 * angle * 0.5), (x + 330, yy + 200 * angle)],
                                      d, [0.95] * 3, 0.0, 1.0, "ground"))
        self.s.apply(ev + [DRY])

    def load(self, brush, p, pal):
        r = pal.recipes[p] if isinstance(p, (int, np.integer)) else p
        return [{"type": "set_mix", "brush": brush, "recipe": r}, {"type": "auto_flow", "brush": brush, "enabled": True}]

    def stroke(self, brush, pts, d, pressures, pickup=0.0, laydown=1.0, group="paint"):
        self.n += 1
        t = 0.0
        samples = []
        for i, ((x, y), q) in enumerate(zip(pts, pressures)):
            if i:
                t += math.hypot(x - pts[i - 1][0], y - pts[i - 1][1]) * 0.9 + 1
            samples.append({"x": round(float(x), 1), "y": round(float(y), 1), "pressure": round(float(q), 3),
                            "timestamp_ms": round(t)})
        e = {"type": "stroke", "surface": "canvas", "brush": brush, "diameter": round(float(d), 1), "group": group,
             "transfer": {"pickup": pickup, "laydown": laydown}, "samples": samples}
        if brush in ("flat", "filbert", "fan", "palette_knife"):
            e["auto_follow"] = True
        return e

    def pass_(self, ref, pal, d, brush="filbert", thresh=6.0, blur=0.28, length=(2, 7), regions=None, normal=None,
              mask=None, density=0.62, pickup=0.0, laydown=1.0, correct=0.0, jitter=1.6, name="pass", canvas=None,
              light_last=True, taper=0.45, angle=None):
        """One layer with one brush. regions is an integer map strokes should not cross."""
        t0 = time.time()
        canvas = self.look() if canvas is None else canvas
        soft = rgb2lab(gaussian_filter(ref, (d * blur, d * blur, 0)))
        have = rgb2lab(gaussian_filter(canvas, (d * blur, d * blur, 0)))
        err = np.sqrt(((soft - have) ** 2).sum(-1))
        if mask is not None:
            err = err * mask
        ang, _ = self.flow(soft, normal, max(d * 0.30, 3))
        if angle is not None:                        # (direction, where): wind, rock layers, slopes
            _, edge = self.flow(soft, None, max(d * 0.30, 3))    # but keep following strong edges
            plain = edge < np.quantile(edge[angle[1]][::17], 0.80)
            ang = np.where(angle[1] & plain, angle[0], ang)
        aim = soft + correct * (soft - have)
        g = max(int(d * density), 3)
        spots = []
        for y in range(0, self.H, g):
            for x in range(0, self.W, g):
                cell = err[y:y + g, x:x + g]
                if cell.mean() < thresh * 0.6 and cell.max() < thresh * 1.6:
                    continue
                j = int(np.argmax(cell + self.rng.random(cell.shape) * 2))
                spots.append((y + j // cell.shape[1], x + j % cell.shape[1]))
        strokes = []
        for y0, x0 in spots:
            colour = aim[y0, x0] + self.rng.normal(0, jitter, 3) * (1, 0.5, 0.5)
            here = soft[y0, x0]
            region = regions[y0, x0] if regions is not None else 0
            pts = [(float(x0), float(y0))]
            for sign in (1, -1):
                x, y, px, py = float(x0), float(y0), None, None
                for _ in range(int(length[1])):
                    a = ang[int(y), int(x)]
                    dx, dy = math.cos(a), math.sin(a)
                    if px is None:
                        dx, dy = dx * sign, dy * sign
                    elif dx * px + dy * py < 0:
                        dx, dy = -dx, -dy
                    if px is not None:
                        dx, dy = 0.6 * dx + 0.4 * px, 0.6 * dy + 0.4 * py
                    x, y = x + dx * d * 0.5, y + dy * d * 0.5
                    if not (1 <= x < self.W - 1 and 1 <= y < self.H - 1):
                        break
                    if regions is not None and regions[int(y), int(x)] != region:
                        break
                    if np.sqrt(((soft[int(y), int(x)] - here) ** 2).sum()) > max(thresh * 1.1, 5):
                        break
                    pts = pts + [(x, y)] if sign == 1 else [(x, y)] + pts
                    px, py = dx, dy
            if len(pts) < 2:
                a = ang[y0, x0]
                e = d * 0.18
                pts = [(x0 - math.cos(a) * e, y0 - math.sin(a) * e), (x0 + math.cos(a) * e, y0 + math.sin(a) * e)]
            strokes.append((pal.nearest(colour), pts))
        # Darks first and lights on top, as in oils. Neighbours inside a colour are shuffled.
        order = np.argsort(pal.lab[:, 0]) if light_last else self.rng.permutation(len(pal.lab))
        ev = []
        for p in order:
            mine = [s for s in strokes if s[0] == p]
            for i, (_, pts) in enumerate(mine):
                if i % 25 == 0:
                    ev += self.load(brush, int(p), pal)
                n = len(pts)
                q = [0.92 - taper * abs(2 * k / max(n - 1, 1) - 1) ** 2 for k in range(n)]
                ev.append(self.stroke(brush, pts, d * self.rng.uniform(0.85, 1.15), q, pickup, laydown, name))
        t1 = time.time()
        self.s.apply(ev + [DRY])
        print(f"{name}: {brush} {d}px, {len(strokes)} strokes, plan {t1 - t0:.1f}s, paint {time.time() - t1:.1f}s, "
              f"mean error before {err.mean():.1f}", flush=True)

    def error(self, ref):
        c = self.look()
        return float(np.sqrt(((rgb2lab(gaussian_filter(ref, (3, 3, 0))) - rgb2lab(gaussian_filter(c, (3, 3, 0)))) ** 2).sum(-1)).mean())

    def hairs(self, ref, pal, mask, direction, count, length, d, vary=7.0, lift=0.0, bend=0.35, name="hair", chunk=60, avoid=None):
        """Single tapered hairs over a painted mass. direction(x, y) gives an angle in radians."""
        soft = rgb2lab(gaussian_filter(ref, (d * 0.6, d * 0.6, 0)))
        ys, xs = np.nonzero(mask)
        pick = self.rng.choice(len(ys), count)
        marks = []
        for y, x in zip(ys[pick], xs[pick]):
            colour = soft[y, x] + np.array([lift + self.rng.normal(0, vary), 0, 0])
            a = direction(x, y) + self.rng.normal(0, 0.28)
            L, c = length * self.rng.uniform(0.55, 1.25), self.rng.normal(0, bend)
            pts, px, py = [], float(x), float(y)
            for i in range(6):
                if avoid is not None and avoid[int(np.clip(py, 0, self.H - 1)), int(np.clip(px, 0, self.W - 1))]:
                    break                            # what is in front stays in front
                pts.append((np.clip(px, 1, self.W - 2), np.clip(py, 1, self.H - 2)))
                px, py = px + math.cos(a) * L / 5, py + math.sin(a) * L / 5
                a += c / 5
            if len(pts) > 1:
                marks.append((pal.nearest(colour), pts))
        ev = []
        for p in np.argsort(pal.lab[:, 0]):
            mine = [m for m in marks if m[0] == p]
            for i, (_, pts) in enumerate(mine):
                if i % chunk == 0:
                    ev += self.load("round", int(p), pal)
                ev.append(self.stroke("round", pts, d * self.rng.uniform(0.7, 1.3), [0.65, 0.8, 0.7, 0.5, 0.3, 0.08][-len(pts):], 0, 1, name))
        self.s.apply(ev + [DRY])

    def marks(self, recipe, strokes, brush="round", laydown=1.0, name="accent", dry=True):
        """Hand-placed strokes: (points, diameter, pressures)."""
        ev = self.load(brush, recipe, None)
        for pts, d, q in strokes:
            q = [q] * len(pts) if np.isscalar(q) else q
            ev.append(self.stroke(brush, pts, d, q, 0, laydown, name))
        self.s.apply(ev + ([DRY] if dry else []))

    def flame(self, x, y, h, lean=0.05):
        """A match flame over a white ground, because fire painted on dark paint dries dull."""
        r = {k: m["recipe"] for k, m in zip(("white", "rim", "orange", "yellow", "core", "blue"),
                                            mix(["#ffffff", "#d8541a", "#f58a1e", "#ffc23c", "#fff0b4", "#3a5fae"]))}
        def tear(scale, base, top, dx=0.0):
            pts = [(x + dx + lean * h * (t ** 1.7), y - h * (base + (top - base) * t)) for t in np.linspace(0, 1, 14)]
            q = [max(0.05, scale * math.sin(math.pi * min(1, (t * 0.90 + 0.10)) ** 0.62) ** 0.9) for t in np.linspace(0, 1, 14)]
            return pts, q
        D = h * 0.46
        for key, sc, b0, b1 in (("rim", 0.98, -0.06, 1.02), ("white", 0.72, -0.02, 0.86), ("orange", 0.80, -0.03, 0.92),
                                ("white", 0.62, 0.02, 0.76), ("yellow", 0.62, 0.02, 0.77), ("white", 0.42, 0.08, 0.60),
                                ("core", 0.42, 0.08, 0.60)):
            pts, q = tear(sc, b0, b1)
            self.marks(r[key], [(pts, D, q)], name="flame")
        self.marks(r["blue"], [([(x - 3, y - h * .015), (x + 3, y - h * .015)], h * 0.13, [.5, .5])], laydown=0.05, name="flame")

    def flakes(self, colour, n, angle, length, d, box=None, keep=None, laydown=0.9):
        """Wind-blown snow. keep(x, y) can protect the focal point."""
        x0, y0, x1, y1 = box or (0, 0, self.W, self.H)
        out = []
        while len(out) < n:
            x, y = self.rng.uniform(x0, x1), self.rng.uniform(y0, y1)
            if keep is not None and not keep(x, y):
                continue
            s = min(self.rng.lognormal(0, 0.42), 1.9)
            L, a = length * s * self.rng.uniform(0.6, 1.4), angle + self.rng.normal(0, 0.10)
            pts = [(np.clip(x + math.cos(a) * L * t, 1, self.W - 2), np.clip(y + math.sin(a) * L * t, 1, self.H - 2)) for t in (0, .5, 1)]
            out.append((pts, max(d * s, 3), [0.25, 0.75, 0.2]))
        self.marks(mix([colour])[0]["recipe"], out, laydown=laydown, name="snow")
