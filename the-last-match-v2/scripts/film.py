"""Lay the painted drawings, flames and snow over each other, move the camera, and write the film.

    python film.py                  the whole film with sound
    python film.py face,gust        only these shots, silent, to film/test.mp4
"""
import math
import subprocess
import sys

import numpy as np
from scipy.ndimage import gaussian_filter

from forms import EYE, LID, LIP, SKIN
from optics import blur, read, resize, slide, warp
from sheets import FS, FX, FY, OUT, SNOW
from shots import BLACK, FPS, LENGTH, ORDER, ROOT, fire, flame, go, keys, sheet

W, H, OW, OH = 2048, 1152, 1920, 1080
Y, X = np.mgrid[0:H, 0:W].astype(np.float32)


def wobble(t, seed):
    return sum(math.sin(t * f + seed * p) * a for f, p, a in ((5.1, 1.3, 0.5), (8.7, 2.1, 0.3), (13.9, 3.7, 0.2)))


class Snow:
    """Three painted sheets that slide past at their own speed. They wrap, so nothing ever jumps back."""

    def __init__(self):
        self.s = {n: (read(OUT / f"snow_{n}_cold.png", "RGBA"), read(OUT / f"snow_{n}_warm.png", "RGBA")) for n in SNOW}
        self.s["near"] = tuple(self.unfocus(a) for a in self.s["near"])
        self.at = {n: np.array([i * 700.0, i * 410.0]) for i, n in enumerate(SNOW)}

    @staticmethod
    def unfocus(a, r=6):
        """The nearest flakes are too close to the lens to be sharp."""
        b = np.concatenate([a[..., :3] * a[..., 3:], a[..., 3:]], 2)
        b = gaussian_filter(b, (r, r, 0), mode="wrap")
        return np.concatenate([b[..., :3] / np.maximum(b[..., 3:], 1e-3), b[..., 3:]], 2).astype(np.float32)

    def move(self, dt, speed, mirror):
        for n, v in (("far", 520), ("mid", 1050), ("near", 2300)):
            self.at[n] += np.array([math.cos(math.radians(160)), math.sin(math.radians(160))]) * v * speed * dt

    def layer(self, name, mirror):
        """Colour (cold, warm) and coverage, shifted by whole and part pixels."""
        return [slide(a, *self.at[name], mirror) for a in self.s[name]]


def over(base, rgb, a):
    a = a[..., None]
    return base * (1 - a) + rgb * a


CAMERA = {   # (zoom, centre x, centre y) at the start and the end of the shot
    "storm": ((1.00, .50, .50), (1.075, .56, .56)),
    "box": ((1.03, .50, .50), (1.10, .53, .50)),
    "strike": ((1.05, .47, .50), (1.13, .50, .48)),
    "face": ((1.00, .50, .50), (1.09, .47, .48)),
    "gust": ((1.04, .47, .50), (1.09, .47, .49)),
    "light": ((1.42, .60, .68), (1.00, .50, .50)),
}


def camera(shot, t):
    k = go(t, 0, LENGTH[shot] - (0.5 if shot == "light" else 0), 0, 1, "both" if shot == "light" else "even")
    a, b = CAMERA[shot]
    z, cx, cy = (p + (q - p) * k for p, q in zip(a, b))
    sx = sy = 0.0
    shake = 0.0
    if shot == "strike":
        shake = 7 * (math.exp(-abs(t - 0.52) * 11) + 1.2 * math.exp(-max(t - 1.97, 0) * 7) * (t > 1.9))
    if shot == "gust":
        shake = keys(t, (0.45, 0.6), (0.7, 6.0), (1.6, 5.0), (2.4, 0.8))
    if shot == "storm":
        shake = 1.6
    sx, sy = shake * wobble(t * 3.1, 1), shake * wobble(t * 3.3, 5)
    s = OW / W * z
    cx = min(max(cx * W + sx, OW / 2 / s), W - OW / 2 / s)
    cy = min(max(cy * H + sy, OH / 2 / s), H - OH / 2 / s)
    return np.array([[s, 0, OW / 2 - cx * s], [0, s, OH / 2 - cy * s]], np.float32)


class Film:
    def __init__(self):
        self.snow, self.kept, self.dabs = Snow(), {}, {}

    def drawing(self, shot, key):
        if self.kept.get("id") != (shot, key):
            z = np.load(ROOT / "refs" / "anim" / shot / f"{key}.npz")
            m = z["mat"]
            up = lambda a: resize(blur(a.astype(np.float32), 1.2), W, H)
            self.kept = {"id": (shot, key), "paint": read(ROOT / "frames" / shot / f"{key}.png", "RGB"),
                         "air": up(m < 0), "face": up(blur(np.isin(m, (SKIN, EYE, LID, LIP)).astype(np.float32), 7)),
                         "wick": z["wick"] * (W / m.shape[1]) if "wick" in z.files else None}
        return self.kept

    def light(self, shot, t):
        """How strongly the flame lights the air."""
        f = flame(shot, t)
        if f is None:
            return 0.0
        return {"strike": keys(t, (1.93, 0), (2.04, 1.5), (2.4, 0.9)), "face": go(t, 0.0, 1.45, 0.25, 1.0),
                "gust": fire(t)[0] / 1.5 if shot == "gust" else 0, "light": 0.8}[shot]

    def frame(self, shot, i):
        t = i / FPS
        step = min(i * 12 // FPS, len(self.sheets[shot]) - 1)
        d = self.drawing(shot, self.sheets[shot][step][0])
        out = d["paint"].copy()
        mirror = shot in ("face", "gust")
        blow = 1.0
        if shot == "gust":
            blow = keys(t, (0.35, 0.8), (0.6, 2.3), (1.7, 2.1), (2.5, 0.7))
        elif shot in ("box", "strike", "face"):
            blow = 0.75
        self.snow.move(1 / FPS, blow, mirror)
        lit, f = self.light(shot, t), flame(shot, step / 12)
        warm = None
        if f is not None and d["wick"] is not None:
            wx, wy, size = d["wick"]
            calm = size * (1.0 if shot != "light" else 1.25)
            cx, cy = wx + math.sin(f[1]) * calm * f[0] * 0.4, wy - math.cos(f[1]) * calm * f[0] * 0.5
            reach = H * (0.36 if shot != "light" else 0.10)
            r2 = (X - cx) ** 2 + (Y - cy) ** 2
            warm = np.exp(-r2 / reach ** 2) * min(lit, 1.3)
            flick = 0.05 * wobble(t * 2.4, 3) * min(lit * 2, 1)
            out *= 1 + (warm * flick)[..., None]                       # the light breathes with the flame
        # Snow behind the figure.
        dim = {"storm": 1.0, "light": 1.0, "box": 0.75, "strike": 0.70, "face": 0.62, "gust": 0.62}[shot]
        def fall(name, amount, where):
            nonlocal out
            cold, hot = self.snow.layer(name, mirror)
            rgb = cold[..., :3] * dim
            if warm is not None:
                w = np.clip(warm * 1.5, 0, 1)[..., None]
                rgb = rgb * (1 - w) + hot[..., :3] * w
            out = over(out, rgb, cold[..., 3] * amount * where)
        wide = shot in ("storm", "light")
        more = 1.0 if shot != "gust" else keys(t, (0.4, 0.8), (0.6, 1.0), (1.8, 1.0), (2.6, 0.75))
        fall("far", (0.85 if wide else 0.60) * more, 1.0 if wide else d["air"])
        fall("mid", 0.80 * more, 1.0 if wide else d["air"])
        if f is not None and d["wick"] is not None:
            n = int(round(step))
            z = read(OUT / "flame" / shot / f"{n:03d}.png", "RGBA").copy()
            s = calm / FS
            # The thin outermost paint is orange fire, not a pale outline, and it has no hard edge.
            deep = np.clip((blur(z[..., 3], 7) - 0.45) / 0.45, 0, 1)[..., None]
            z[..., :3] = blur(z[..., :3] * z[..., 3:], 2.5) / np.maximum(blur(z[..., 3], 2.5), 0.05)[..., None] * deep + np.array([0.93, 0.42, 0.10], np.float32) * (1 - deep)
            z[..., 3] = np.clip(blur(z[..., 3], 3.5) * 1.7 - 0.7, 0, 1)
            M = np.array([[s, 0, wx - FX * s], [0, s, wy - FY * s]], np.float32)
            z[..., :3] *= z[..., 3:]
            q = warp(blur(z, 0.45 / s) if s < 0.5 else z, M, W, H)
            halo = np.exp(-r2 / (calm * 0.62 * max(f[0], 0.3)) ** 2) * 0.30 * min(lit + 0.2, 1.1)
            out = out + halo[..., None] * np.array([1.0, 0.55, 0.16], np.float32) * (1 - out)
            out = out * (1 - q[..., 3:]) + q[..., :3]
        if shot == "strike":
            self.sparks(out, d, t)
        guard = 1.0 if wide else 1 - np.clip(d["face"] * 1.5, 0, 1) * 0.9
        if not wide:
            fall("mid", 0.22 * more, (1 - d["air"]) * guard)
        fall("near", (0.50 if wide else 0.42) * more, guard)
        if shot == "light":
            # The world goes dark first. The match stays a moment longer.
            night, last = go(t, 2.35, 3.15), go(t, 3.15, 3.5, 0, 1, "in")
            keep = np.exp(-((X - wx) ** 2 + (Y - wy) ** 2) / (H * 0.045) ** 2)
            ember = np.array([1.0, 0.72, 0.42], np.float32)
            out = out * (1 - night) + out * ember * (night * (1 - last) * keep)[..., None]
        pic = warp(out, camera(shot, t), OW, OH, True)
        return (np.clip(pic, 0, 1) * 255 + 0.5).astype(np.uint8)

    def sparks(self, out, d, t):
        """Struck sparks: small painted flames, thrown along the stroke."""
        dab = read(OUT / "flame" / "face" / "030.png", "RGBA")
        blurred = self.dabs
        for t0, n, seed in ((0.44, 16, 1), (0.50, 14, 2), (1.92, 26, 3), (1.98, 26, 4)):
            a = t - t0
            if not 0 <= a < 0.5:
                continue
            rng = np.random.default_rng(seed)
            key = self.sheets["strike"][int(t0 * 12)][0]
            x0, y0 = np.load(ROOT / "refs" / "anim" / "strike" / f"{key}.npz")["wick"][:2] * 2
            for _ in range(n):
                th, v, life = rng.normal(-0.35, 0.75), rng.uniform(300, 1300), rng.uniform(0.12, 0.45)
                if a > life:
                    continue
                vx, vy = math.cos(th) * v, math.sin(th) * v + 900 * a
                x, y = x0 + math.cos(th) * v * a, y0 + math.sin(th) * v * a + 450 * a * a
                s = rng.uniform(0.05, 0.11) * (1 - a / life) + 0.02
                b = math.atan2(vy, vx) + math.pi / 2
                M = np.array([[s * math.cos(b), -s * math.sin(b), 0], [s * math.sin(b), s * math.cos(b), 0]], np.float32)
                M[:, 2] = np.array([24, 24]) - M[:, :2] @ np.array([FX, FY - FS / 2])
                q = warp(blurred[round(s, 2)] if round(s, 2) in blurred else blurred.setdefault(round(s, 2), blur(dab, 0.4 / s)), M, 48, 48)
                ix, iy = int(x) - 24, int(y) - 24
                if 0 <= ix < W - 48 and 0 <= iy < H - 48:
                    p = out[iy:iy + 48, ix:ix + 48]
                    p[:] = p * (1 - q[..., 3:]) + q[..., :3] * q[..., 3:]


def run(shots, out, sound=None):
    out.parent.mkdir(exist_ok=True)
    film = Film()
    film.sheets = {s: sheet(s) for s in ORDER}
    cmd = ["ffmpeg", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{OW}x{OH}", "-r", str(FPS), "-i", "-"]
    if sound:
        cmd += ["-i", str(sound), "-c:a", "aac", "-b:a", "256k", "-shortest"]
    p = subprocess.Popen(cmd + ["-c:v", "libx264", "-crf", "15", "-preset", "medium", "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(out)],
                         stdin=subprocess.PIPE)
    for shot in shots:
        for i in range(round(LENGTH[shot] * FPS)):
            p.stdin.write(film.frame(shot, i).tobytes())
        print(shot, flush=True)
    if sound:
        p.stdin.write(bytes(OW * OH * 3) * round(BLACK * FPS))
    p.stdin.close()
    p.wait()


if __name__ == "__main__":
    if len(sys.argv) > 1:
        run(sys.argv[1].split(","), ROOT / "film" / "test.mp4")
    else:
        run(ORDER, ROOT / "film" / "the-last-match.mp4", ROOT / "film" / "sound.wav")
