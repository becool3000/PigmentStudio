"""Paint one of the key stills: python stills.py face|hands|wide"""
import sys
import time

from forms import BEARD, BROW, COAT, EYE, FUR, GLOVE, HEADRED, LID, LIP, ROCK, SKIN, SNOW, TRAY, WOOD
from paint_face import *

WIND = math.radians(160)                 # the storm blows from the right, over the cliff
LIGHTING = {"enabled": True, "impasto_depth": 1.5, "canvas_weave": 0.22, "specular_sheen": 0.06,
            "light_angle_deg": 135, "light_elevation_deg": 50, "neural_gloss": True}


def soft(mask, r):
    return np.clip(gaussian_filter(mask.astype(float), r) * 2, 0, 1)


def finish(s, name, relief=1.5):
    s.send({"op": "capture", "out": str(s.dir / "flat.png")})
    s.send({"op": "set_lighting", "lighting": dict(LIGHTING, impasto_depth=relief)})
    s.send({"op": "render", "out": str(s.dir / f"{name}.png")})
    s.send({"op": "render", "out": str(s.dir / f"{name}.pigment")})
    s.send({"op": "save_recording", "path": str(s.dir / f"{name}.json")})


def recipe(hexa):
    return mix([hexa])[0]["recipe"]


def face(s):
    r = ready("face")
    ref, m = r["unlit"], r["mat"]
    lab = rgb2lab(ref)
    x, y = np.meshgrid(np.arange(W), np.arange(H))
    wx, wy, size = r["wick"]
    pal = Palette(lab[::3, ::3], 48, weight=(0.3 + (m >= 0) + 3.0 * np.isin(m, (SKIN, EYE, LID, LIP)))[::3, ::3])
    p = Painter(s, W, H)
    p.ground(ref, d=170, pal=pal)
    back = m < 0
    around = np.arctan2(y - (wy - size / 2), x - wx) + math.pi / 2       # air turns around the light
    near = np.exp(-(((x - wx) ** 2 + (y - wy) ** 2) / (H * 0.42) ** 2))
    air = (np.where(near > 0.3, around, WIND), back)
    kw = dict(regions=m, normal=r["normal"], angle=air)
    p.pass_(ref, pal, 90, thresh=3.0, name="block", jitter=1.2, **kw)
    p.pass_(ref, pal, 44, thresh=4.0, name="form", **kw)
    p.pass_(ref, pal, 22, thresh=5.0, name="planes", correct=0.3, mask=0.35 + 0.65 * ~back, **kw)
    feature = np.isin(m, (SKIN, EYE, LID, LIP, WOOD, HEADRED, BROW)) | (np.isin(m, (GLOVE,)) & (y < H * 0.93))
    p.pass_(ref, pal, 11, thresh=4.5, name="features", correct=0.4, mask=soft(feature, 5), jitter=0.8, **kw)
    eyes = soft(np.isin(m, (EYE, LID)), 6)
    p.pass_(ref, pal, 6, "round", thresh=4.5, name="eyes", correct=0.5, mask=eyes, jitter=0.3, length=(2, 9), **kw)
    p.look("before_hair")
    front = gaussian_filter(np.isin(m, (GLOVE, WOOD)).astype(float), 4) > 0.15
    fy, fx = np.nonzero(np.isin(m, (SKIN, LID)))
    cx, cy = fx.mean(), fy.mean()
    p.hairs(ref, pal, np.isin(m, (FUR,)), lambda a, b: math.atan2(b - cy, a - cx) + 0.25, 2600, 62, 8, vary=6, lift=0.5, name="fur", avoid=front)
    p.hairs(ref, pal, np.isin(m, (BEARD,)), lambda a, b: math.pi / 2 + (a - cx) * -0.0012, 1100, 40, 6, vary=6, lift=0.5, name="beard", avoid=front)
    p.hairs(ref, pal, np.isin(m, (BROW,)), lambda a, b: -0.35 if a > cx else -2.6, 110, 26, 5, vary=4, name="brow")
    # Catchlights: the flame, reflected twice.
    cream = recipe("#fff3cf")
    spots = [([(ex - 9, ey - 9), (ex - 7, ey - 1)], 9, [0.5, 0.8]) for ex, ey in r["irises"]]
    p.marks(cream, spots, name="catchlight")
    p.flame(wx, wy, size * 1.12, lean=0.06)
    clear = lambda a, b: not (m[int(b), int(a)] in (SKIN, EYE, LID, LIP, BROW, GLOVE)) and math.hypot(a - wx, b - wy + size / 2) > size * 0.8
    p.flakes("#4d6d92", 90, WIND, 34, 8, keep=lambda a, b: clear(a, b) and m[int(b), int(a)] < 0 and near[int(b), int(a)] < 0.35)
    p.flakes("#f0a45c", 34, WIND, 26, 8, keep=lambda a, b: clear(a, b) and near[int(b), int(a)] > 0.35)
    p.flakes("#8fb0cf", 14, WIND, 52, 11, keep=lambda a, b: clear(a, b) and a > W * 0.62 or b < H * 0.2 and a < W * .4)
    return p, ref


def hands(s):
    r = ready("hands")
    ref, m = r["ref"], r["mat"]
    lab = rgb2lab(ref)
    x, y = np.meshgrid(np.arange(W), np.arange(H))
    pal = Palette(lab[::3, ::3], 46, weight=(0.35 + (m >= 0) + 5.0 * np.isin(m, (TRAY, WOOD, HEADRED)))[::3, ::3])
    p = Painter(s, W, H)
    p.ground(ref, d=170, pal=pal, angle=-0.3)
    back = m < 0
    kw = dict(regions=m, normal=r["normal"], angle=(np.full((H, W), WIND), back))
    p.pass_(ref, pal, 100, thresh=2.6, name="block", **kw)
    p.pass_(ref, pal, 46, thresh=3.6, name="form", **kw)
    p.pass_(ref, pal, 22, thresh=4.5, name="planes", correct=0.3, mask=0.3 + 0.7 * ~back, **kw)
    p.pass_(ref, pal, 11, thresh=4.5, name="detail", correct=0.4, mask=soft(~back & (m != FUR) & (m != COAT), 4), jitter=0.8, **kw)
    p.pass_(ref, pal, 6, "round", thresh=5, name="match", correct=0.4, mask=soft(np.isin(m, (WOOD, HEADRED)), 5), jitter=0.3, **kw)
    fur = m == FUR
    left, right = fur & (x < W / 2), fur & (x >= W / 2)
    p.hairs(ref, pal, left, lambda a, b: math.radians(-28) , 900, 74, 9, vary=8, lift=1, name="cuff")
    p.hairs(ref, pal, right, lambda a, b: math.radians(-128), 900, 74, 9, vary=8, lift=1, name="cuff")
    # One warm-white glint makes the match head the only thing worth looking at.
    ys, xs = np.nonzero(m == HEADRED)
    hx, hy, hr = xs.mean(), ys.mean(), max(np.ptp(ys) / 2, 8)
    p.marks(recipe("#ffb9a0"), [([(hx - hr * 0.7, hy - hr * 0.45), (hx + hr * 0.5, hy - hr * 0.35)], hr * 0.42, [0.5, 0.35])])
    head = lambda a, b: math.hypot(a - hx, b - hy) > 260
    p.flakes("#557494", 130, WIND, 30, 7, keep=lambda a, b: m[int(b), int(a)] < 0)
    p.flakes("#b9cbdb", 46, WIND, 24, 7, keep=head)
    p.flakes("#a9bfd2", 8, WIND, 80, 13, keep=lambda a, b: head(a, b) and m[int(b), int(a)] < 0)
    return p, ref


def wide(s):
    r = ready("wide")
    ref, m = r["ref"], r["mat"]
    lab = rgb2lab(ref)
    x, y = np.meshgrid(np.arange(W), np.arange(H))
    wx, wy, size = r["wick"]
    spot = np.exp(-(((x - wx - 30) ** 2 + (y - wy) ** 2) / 150.0 ** 2))
    pal = Palette(lab[::3, ::3], 52, weight=(1 + 45 * spot)[::3, ::3])
    p = Painter(s, W, H)
    p.ground(ref, d=170, pal=pal, angle=-0.25)
    course = np.full((H, W), WIND)
    course = np.where(m < -1, r["course"], course)
    strata = math.radians(104) + 0.30 * np.sin(x * 0.006 + np.sin(y * 0.007) * 1.7)
    course = np.where(m == ROCK, strata, course)
    kw = dict(regions=m, normal=r["normal"], angle=(course, (m < 0) | (m == ROCK)))
    p.pass_(ref, pal, 100, "flat", thresh=2.4, name="block", mask=1 - spot, **kw)
    p.pass_(ref, pal, 46, thresh=3.2, name="form", mask=1 - spot, **kw)
    p.pass_(ref, pal, 22, thresh=4.0, name="planes", correct=0.3, **kw)
    kw["angle"] = (course, (m < -1) | (m == ROCK) & (spot < 0.2))
    p.pass_(ref, pal, 11, thresh=4.5, name="detail", correct=0.4, mask=np.clip(spot * 3, 0, 1) + 0.5 * (m < -1), jitter=0.8, **kw)
    p.pass_(ref, pal, 6, "round", thresh=2.4, name="figure", blur=0.2, correct=0.5, mask=(spot > 0.25) * 1.0, jitter=0.3, **kw)
    p.pass_(ref, pal, 4, "round", thresh=3.0, name="little face", blur=0.2, correct=0.5, jitter=0.2, density=0.8,
            mask=soft(np.isin(m, (SKIN, EYE, LID, LIP, BROW, BEARD, FUR, 16)), 3), **kw)
    p.flame(wx, wy + size * 0.35, size * 1.1, lean=0.10)
    calm = lambda a, b: math.hypot(a - wx - 50, b - wy) > 230 and not (m[int(b), int(a)] == ROCK and a > W * 0.62 and b > H * 0.35)
    p.flakes("#7393b3", 620, WIND, 16, 4, keep=calm)
    p.flakes("#a9c1d6", 230, WIND, 26, 6, keep=calm)
    p.flakes("#c6d8e6", 22, WIND, 64, 10, laydown=0.6, keep=lambda a, b: calm(a, b) and math.hypot(a - wx, b - wy) > 420)
    p.flakes("#ffc27a", 16, WIND, 14, 5, box=(wx - 150, wy - 120, wx + 60, wy + 90), keep=lambda a, b: math.hypot(a - wx, b - wy) > 45 and (m[int(b), int(a)] < 0 or m[int(b), int(a)] == SNOW))
    return p, ref


if __name__ == "__main__":
    t, name = time.time(), sys.argv[1]
    with Studio(ROOT / "stills" / name) as s:
        s.send({"op": "set_canvas_size", "width": W, "height": H})
        p, ref = {"face": face, "hands": hands, "wide": wide}[name](s)
        finish(s, name, 0.6 if name == "wide" else 1.3)       # small figures drown in heavy relief
        print(name, p.n, "strokes, error", round(p.error(ref), 2), "seconds", round(time.time() - t), s.warnings)
