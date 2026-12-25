"""Paint every drawing of a shot: python animate.py <shot> [last drawing]
One at a time: a session needs about 8 GB. Drawings that exist are kept, so delete them to paint them again.
The first drawing is a full painting. Each later one goes over it, only where the picture changed."""
import math
import sys
import time

import numpy as np
from PIL import Image
from scipy.ndimage import binary_dilation, gaussian_filter
from skimage.color import rgb2lab

from fast import Fast, blur
from forms import BEARD, BROW, COAT, EYE, FUR, GLOVE, HEADRED, LID, LIP, ROCK, SKIN, SNOW, TRAY, WOOD, WOOL
from painter import Palette
from shots import ROOT, sheet
from stills import LIGHTING, WIND, soft
from studio import Studio

W, H = 2048, 1152
RELIEF = {"storm": 0.5, "light": 0.5}


def load(shot, key, wait=3000):
    f = ROOT / "refs" / "anim" / shot / f"{key}.npz"
    t = time.time()
    while not f.exists():                       # the modelling runs alongside
        if time.time() - t > wait:
            raise SystemExit(f"{f} never arrived")
        time.sleep(1)
    z = np.load(f)
    r = {k: z[k] for k in z.files}
    r["ref"] = r.get("img_unlit", r["img"]).astype(np.float32)
    return r


def roots(rng, n, L, d, w, h):
    return [(rng.uniform(0, W), rng.uniform(0, H), rng.normal(0, 0.28), L * rng.uniform(0.55, 1.25), rng.normal(0, 0.35),
             d * rng.uniform(0.7, 1.3), rng.normal(0.5, 6)) for _ in range(n)]


class Shot:
    def __init__(self, shot, s, last=None):
        self.shot, self.s = shot, s
        self.keys = list(dict.fromkeys(k for k, _ in sheet(shot)))[:last]
        self.first = load(shot, self.keys[0])
        self.h, self.w = self.first["mat"].shape
        self.p = Fast(s, W, H, self.w, self.h)
        self.y, self.x = np.mgrid[0:self.h, 0:self.w].astype(np.float32)
        rng = np.random.default_rng(3)
        self.fur = roots(rng, {"face": 15000, "gust": 15000}.get(shot, 26000), 62 if shot in ("face", "gust") else 74, 8, self.w, self.h)
        self.beard = roots(rng, 24000, 40, 6, self.w, self.h)
        self.brow = roots(rng, 26000, 26, 5, self.w, self.h)
        self.done, self.count = None, 0

    def fresh(self, s):
        """Go on with an empty canvas in a new Studio session, keeping palette and hairs."""
        self.s, self.p = s, Fast(s, W, H, self.w, self.h, seed=7 + self.count)
        self.done, self.count = None, 0

    def share(self, key):
        """How much of the picture the next drawing changes."""
        if self.done is None:
            return 1.0
        d = np.sqrt(((rgb2lab(load(self.shot, key)["ref"]) - self.done) ** 2).sum(-1)).astype(np.float32)
        return float((blur(d, 1.2) > 2.2).mean())

    def palette(self):
        """One palette for the whole shot, so colours stay steady."""
        pick = [self.keys[i] for i in sorted({round(v) for v in np.linspace(0, len(self.keys) - 1, 6)})]
        labs, weights = [], []
        for k in pick:
            r = load(self.shot, k)
            labs.append(rgb2lab(r["ref"])[::2, ::2])
            m = r["mat"]
            weight = 0.3 + (m >= 0) + 3.0 * np.isin(m, (SKIN, EYE, LID, LIP)) + 4.0 * np.isin(m, (TRAY, WOOD, HEADRED))
            if self.shot in ("storm", "light"):
                weight = 1 + 45 * self.spot(r)
            weights.append(weight[::2, ::2])
        self.pal = Palette(np.stack(labs), 64, weight=np.stack(weights))

    def spot(self, r):
        wx, wy, _ = r["wick"]
        return np.exp(-(((self.x - wx - 15) ** 2 + (self.y - wy) ** 2) / (75.0 * self.w / 1024) ** 2))

    def angles(self, r):
        m = r["mat"]
        if self.shot in ("storm", "light"):
            x, y = self.x * 2, self.y * 2
            course = np.where(m < -1, r["course"], WIND)
            course = np.where(m == ROCK, math.radians(104) + 0.30 * np.sin(x * 0.006 + np.sin(y * 0.007) * 1.7), course)
            return course, (m < 0) | (m == ROCK)
        if self.shot in ("box", "strike"):
            return np.full(m.shape, WIND), m < 0
        wx, wy, size = r["wick"]
        near = np.exp(-(((self.x - wx) ** 2 + (self.y - wy) ** 2) / (self.h * 0.42) ** 2))
        return np.where(near > 0.3, np.arctan2(self.y - (wy - size / 2), self.x - wx) + math.pi / 2, WIND), m < 0

    def hairs(self, r):
        """Every hair of this drawing: [(name, hairs)], and the area they cover."""
        m, k = r["mat"], self.p.k
        if self.shot in ("storm", "light"):
            return [], np.zeros(m.shape, bool)
        at = lambda q: m[min(int(q[1] / k), self.h - 1), min(int(q[0] / k), self.w - 1)]
        front = gaussian_filter(np.isin(m, (GLOVE, WOOD, HEADRED)).astype(np.float32), 2) > 0.15
        if self.shot in ("box", "strike"):
            mid = W * (0.5 if self.shot == "box" else 0.45)
            sets = [("cuff", [(x, y, a + math.radians(-28 if x < mid else -128), L, c, d, l) for x, y, a, L, c, d, l in self.fur if at((x, y)) == FUR])]
        else:
            fy, fx = np.nonzero(np.isin(m, (SKIN, LID)))
            cx, cy = fx.mean() * k, fy.mean() * k
            sets = [("fur", [(x, y, a + math.atan2(y - cy, x - cx) + 0.25, L, c, d, l) for x, y, a, L, c, d, l in self.fur if at((x, y)) == FUR]),
                    ("beard", [(x, y, a + math.pi / 2 - (x - cx) * 0.0012, L, c, d, l) for x, y, a, L, c, d, l in self.beard if at((x, y)) == BEARD]),
                    ("brow", [(x, y, a + (-0.35 if x > cx else -2.6), L, c, d, l) for x, y, a, L, c, d, l in self.brow if at((x, y)) == BROW])]
        grown, area = [], np.zeros(m.shape, bool)
        for name, s in sets:
            g, covered = self.p.grow(s, front)
            grown.append((name, g))
            area |= covered
        return grown, binary_dilation(area, iterations=2)

    def catchlights(self, r):
        """The flame in both eyes, as long as they are open and lit."""
        power, m = self.pose.get("power", 1.5), r["mat"]
        if "irises" not in r or power < 0.25 or self.pose.get("squint", 0) > 0.7:
            return
        k = self.p.k
        spots = []
        for ex, ey in r["irises"]:
            if m[int(ey), int(ex)] == EYE:
                f = min(1.0, 0.6 + power * 0.3)
                spots.append(([(ex * k - 9, ey * k - 9), (ex * k - 7, ey * k - 1)], 9 * f, [0.5, 0.8]))
        if spots:
            self.p.marks(self.cream, spots, name="catchlight")

    def draw(self, key, pose):
        r, p = load(self.shot, key), self.p
        self.pose = pose
        ref, m = r["ref"], r["mat"]
        kw = dict(regions=m, normal=r["normal"], angle=self.angles(r))
        n = 0
        grown, hair = self.hairs(r)
        if self.done is None:
            p.w, p.h = self.w, self.h
            big = np.asarray(Image.fromarray((ref * 255).astype("uint8")).resize((W, H), Image.BICUBIC), np.float32) / 255
            p.ground(big, d=170, pal=self.pal, angle=-0.25)
            full = np.ones((self.h, self.w), np.float32)
            n += p.fast_pass(ref, self.pal, 100, thresh=2.6, name="block", **kw)
            where, big, near = full > 0, full, full
            self.done, self.mat = rgb2lab(ref), m
        else:
            lab = rgb2lab(ref)
            diff = blur(np.sqrt(((lab - self.done) ** 2).sum(-1)).astype(np.float32), 1.2)
            where = binary_dilation((diff > 2.2) | (m != self.mat) & (diff > 1.0) | self.hair & ~hair, iterations=5)      # hairs that moved away too
            big = np.clip(gaussian_filter(where.astype(np.float32), 9) * 4 - 2.2, 0, 1)        # large strokes keep away from the border,
            near = np.clip(gaussian_filter(binary_dilation(where, iterations=14).astype(np.float32), 2.5) * 1.6, 0, 1)   # small ones mend it
            self.done = np.where(where[..., None], lab, self.done)
            self.mat = m
        self.hair = hair
        spot = self.spot(r) if self.shot in ("storm", "light") else None
        wide = spot is not None
        ground = 1 - spot if wide else 1.0
        n += p.fast_pass(ref, self.pal, 46, thresh=3.4, mask=big * ground, name="form", **kw)
        tight = 0.62 if where.all() and self.count == 0 else 0.72
        self.count += 1
        solid = 0.4 + 0.6 * (m != -1) if not wide else 1.0
        n += p.fast_pass(ref, self.pal, 22, thresh=4.6, correct=0.3, mask=near * solid, name="planes", density=tight, **kw)
        fine = np.clip(spot * 3, 0, 1) + 0.5 * (m < -1) if wide else 0.25 + 0.75 * soft((m >= 0) & (m != COAT) & (m != FUR), 2.5)
        n += p.fast_pass(ref, self.pal, 11, thresh=4.5, correct=0.4, mask=near * fine, jitter=0.6, name="detail", density=tight * 1.2, **kw)
        if wide:
            n += p.fast_pass(ref, self.pal, 6, "round", thresh=2.4, soften=0.2, correct=0.5, mask=near * (spot > 0.25), jitter=0.3, name="figure", **kw)
            n += p.fast_pass(ref, self.pal, 4, "round", thresh=3.0, soften=0.2, correct=0.5, jitter=0.2, density=0.8, name="little face",
                             mask=near * soft(np.isin(m, (SKIN, EYE, LID, LIP, BROW, BEARD, FUR, WOOL)), 1.5), **kw)
        else:
            small = soft(np.isin(m, (EYE, LID, LIP, WOOD, HEADRED)), 3)
            n += p.fast_pass(ref, self.pal, 6, "round", thresh=4.5, correct=0.5, mask=near * small, jitter=0.3, name="eyes", **kw)
        flat = rgb2lab(np.clip(blur(ref, 1.5), 0, 1))
        for name, g in grown:
            n += p.strands(flat, self.pal, g, binary_dilation(where, iterations=16), name)
        self.catchlights(r)
        return n, float(where.mean())


def begin(folder, relief):
    s = Studio(folder)
    s.send({"op": "set_canvas_size", "width": W, "height": H})
    s.send({"op": "set_lighting", "lighting": dict(LIGHTING, impasto_depth=relief)})
    return s


def main(shot, last=None):
    from stills import recipe
    out = ROOT / "frames" / shot
    out.mkdir(parents=True, exist_ok=True)
    busy = out / "busy"
    if busy.exists():
        print(shot, "is being painted already")
        return
    busy.touch()
    poses, relief = dict(reversed(sheet(shot))), RELIEF.get(shot, 0.8)
    t0, used, part_no, warnings = time.time(), 0, 1, {}
    s = begin(out / "session", relief)
    a = Shot(shot, s, last)
    a.cream = recipe("#fff3cf")
    a.palette()
    for i, key in enumerate(a.keys):
        if (out / f"{key}.png").exists():          # painted before an interruption
            continue
        t = time.time()
        # Studio remembers every stroke and slows down. When most of the picture changes anyway, start on a clean canvas.
        change = a.share(key) if used > 90000 else 0
        if change > 0.40 or used > 240000 and change > 0.18:
            warnings.update(s.warnings)
            s.close()
            part_no += 1
            s = begin(out / "session", relief)
            a.fresh(s)
            used = 0
        n, part = a.draw(key, poses[key])
        used += n
        t1 = time.time()
        s.send({"op": "render", "out": str(out / f"{key}.png")})
        print(f"{shot} {i + 1}/{len(a.keys)} {key}: {n} strokes, {part:.0%} changed, canvas {part_no}, {t1 - t:.1f}s", flush=True)
    s.close()
    busy.unlink()
    print(shot, "done in", round(time.time() - t0), "s, warnings", dict(warnings, **s.warnings), flush=True)


if __name__ == "__main__":
    main(sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else None)
