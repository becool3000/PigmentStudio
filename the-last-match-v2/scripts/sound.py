"""The soundtrack, made from noise and a few plucked strings: python sound.py"""
import numpy as np
from scipy.io import wavfile
from scipy.signal import butter, fftconvolve, sosfilt, sosfiltfilt

from shots import BLACK, LENGTH, ORDER, ROOT, fire, flame, keys

SR = 48000
rng = np.random.default_rng(11)
START = dict(zip(ORDER, np.cumsum([0] + [LENGTH[s] for s in ORDER])))
END = sum(LENGTH.values())
N = int((END + BLACK) * SR)
T = np.arange(N) / SR


def noise(n=N):
    return rng.standard_normal(n)


def band(x, lo, hi, order=2):
    return sosfilt(butter(order, [lo, hi], "band", fs=SR, output="sos"), x)


def slow(rate, seed, n=N):
    """A smooth random curve between 0 and 1."""
    r = np.random.default_rng(seed)
    k = r.uniform(0, 1, int(n / SR * rate) + 4)
    x = np.arange(n) / SR * rate
    i = x.astype(int)
    f = x - i
    f = f * f * (3 - 2 * f)
    return k[i] * (1 - f) + k[i + 1] * f


def env(points):
    t, v = zip(*points)
    return np.interp(T, t, v)


def put(track, at, sound, gain=1.0, pan=0.0):
    i = int(at * SR)
    if i >= N:
        return
    s = sound[: N - i] * gain
    a = (pan + 1) * np.pi / 4
    track[i:i + len(s), 0] += s * np.cos(a) * 1.414
    track[i:i + len(s), 1] += s * np.sin(a) * 1.414


def shape(n, attack, decay):
    t = np.arange(n) / SR
    return np.clip(t / attack, 0, 1) * np.exp(-t / decay)


def wind():
    """Low rumble, a hollow middle, and a whistle that follows the gusts."""
    s = START
    force = env([(0, 0.0), (0.5, 1.5), (s["box"] - 0.05, 1.7), (s["box"] + 0.1, 0.42), (s["strike"], 0.40), (s["face"], 0.32), (s["gust"] + 0.25, 0.26),
                 (s["gust"] + 0.60, 1.8), (s["gust"] + 1.7, 1.35), (s["gust"] + 2.5, 0.24), (s["light"] - 0.02, 0.20), (s["light"] + 0.15, 1.0), (END - 1.2, 0.85), (END, 0.10), (END + 0.5, 0.0)])
    out = np.zeros((N, 2))
    for ch in (0, 1):
        g = 0.55 + 0.45 * slow(0.9, 3 + ch) * slow(2.3, 9 + ch) * 1.6
        low = band(noise(), 60, 240) * 1.7
        mid = band(noise(), 250, 900) * 0.85 * (0.4 + slow(1.3, 21 + ch))
        high = band(noise(), 2200, 6500) * 0.22 * slow(2.1, 31 + ch)
        whistle = np.zeros(N)
        for f0, seed in ((430, 41), (655, 47)):
            f = f0 * (1 + 0.22 * slow(0.7, seed) + 0.05 * slow(3, seed + 1))
            wob = sosfiltfilt(butter(2, 28, "low", fs=SR, output="sos"), noise()) * 9
            whistle += np.sin(2 * np.pi * np.cumsum(f) / SR + ch) * wob * slow(0.8, seed + 2) ** 2 * 0.10
        out[:, ch] = (low + mid + high + whistle * np.clip(force, 0, 1.2)) * g * force
    return out * 0.20


def scrape(d, lo, hi, grain=70):
    n = int(d * SR)
    g = np.interp(np.arange(n) / SR * grain, np.arange(int(d * grain) + 3), rng.uniform(0.2, 1, int(d * grain) + 3) ** 2)
    return band(noise(n), lo, hi) * g


def tap(f, decay, bright=0.5):
    n = int(decay * 8 * SR)
    t = np.arange(n) / SR
    return (np.sin(2 * np.pi * f * t) + bright * band(noise(n), f * 2, f * 7)) * shape(n, 0.0008, decay)


def crackle(d, rate, seed, size=1.0):
    """Little snaps of burning wood."""
    r = np.random.default_rng(seed)
    out = np.zeros(int(d * SR))
    t = 0.0
    while True:
        t += r.exponential(1 / rate)
        if t > d - 0.05:
            return out
        n = int(r.uniform(0.002, 0.014) * SR)
        f = r.uniform(1200, 5200)
        s = band(r.standard_normal(n + 200), f * 0.6, min(f * 1.7, 20000))[200:] * np.exp(-np.arange(n) / n * 5) * r.lognormal(-0.8, 0.8) * size
        i = int(t * SR)
        out[i:i + n] += s


def string(f, d, soft=0.35):
    """A plucked string with a felt touch."""
    n, k = int(d * SR), int(SR / f)
    x = sosfilt(butter(1, 1800, "low", fs=SR, output="sos"), rng.standard_normal(k * 2))[k:]
    x -= x.mean()
    out, buf = np.zeros(n), x.copy()
    for i in range(0, n, k):
        m = min(k, n - i)
        out[i:i + m] = buf[:m]
        buf = (0.5 - soft * 0.08) * buf + (0.498 + soft * 0.08 - 0.001) * np.roll(buf, 1)
    out *= np.clip(np.arange(n) / (0.006 * SR), 0, 1) * np.clip((n - np.arange(n)) / (0.3 * SR), 0, 1)
    out = np.interp(np.arange(n) * f * k / SR, np.arange(n), out, right=0.0)          # exact pitch, not the nearest whole period
    return out / (np.abs(out).max() + 1e-9)


def pad(f, points):
    v = sum(np.sin(2 * np.pi * f * k * T * (1 + 0.0009 * np.sin(2 * np.pi * 0.21 * T + k)) + k) / k ** 1.7 for k in (1, 2, 3, 4))
    return v * env(points)


def main():
    s, fx, music = START, np.zeros((N, 2)), np.zeros((N, 2))
    fx += wind()
    b = s["box"]
    put(fx, b + 0.34, scrape(0.26, 700, 5200, 90), 0.42, 0.15)                 # the tray sticks, then slides
    put(fx, b + 0.80, scrape(0.48, 600, 4800, 80), 0.48, 0.2)
    put(fx, b + 1.28, tap(310, 0.018), 0.30, 0.2)
    for i, (dt, g) in enumerate(((1.34, 0.26), (1.47, 0.17), (1.60, 0.10), (1.71, 0.05))):  # one match rolling in an empty box
        put(fx, b + dt, tap(1150 + 160 * i, 0.007, 0.8), g, 0.25)
    put(fx, b + 2.62, tap(900, 0.006, 0.9), 0.12, 0.25)
    k = s["strike"]
    dry = scrape(0.27, 1500, 9000, 160) * np.linspace(0.5, 1, int(0.27 * SR))
    put(fx, k + 0.34, dry, 0.75, 0.1)                                          # the first strike fails
    put(fx, k + 0.60, crackle(0.25, 40, 5), 0.25, 0.2)
    put(fx, k + 1.60, tap(240, 0.012), 0.12)
    put(fx, k + 1.81, scrape(0.20, 1300, 9500, 170), 0.95, 0.0)                # the second one catches
    n = int(1.5 * SR)
    burst = band(noise(n), 500, 9000) * shape(n, 0.035, 0.16) + 0.5 * band(noise(n), 90, 500) * shape(n, 0.05, 0.26) * 2
    put(fx, k + 1.94, burst, 0.80, 0.05)
    put(fx, k + 2.0, band(noise(n), 3000, 11000) * shape(n, 0.05, 0.5), 0.10, 0.05)
    # The flame's own voice follows its height all through the film.
    h = np.zeros(N)
    lean = np.zeros(N)
    for shot in ("strike", "face", "gust", "light"):
        a = np.arange(0, LENGTH[shot], 0.01)
        f = [flame(shot, t) or (0, 0) for t in a]
        i, j = int(s[shot] * SR), int((s[shot] + LENGTH[shot]) * SR)
        x = np.arange(j - i) / SR
        amount = 0.35 if shot == "light" else 1.0
        h[i:j] = np.interp(x, a, [v[0] * amount for v in f])
        lean[i:j] = np.interp(x, a, [abs(v[1]) for v in f])
    h *= env([(0, 1), (END - 0.15, 1), (END, 0)])
    burn = band(noise(), 180, 900) * (0.10 + 0.05 * slow(9, 77)) * h
    flutter = band(noise(), 120, 700) * np.clip(lean - 0.3, 0, 1) * np.clip(h + 0.2, 0, 1) * (0.5 + 0.5 * np.sin(2 * np.pi * np.cumsum(13 + 9 * slow(2, 78)) / SR)) * 0.55
    snaps = np.zeros(N)
    c = crackle(END - s["face"], 7, 8)
    snaps[int(s["face"] * SR):int(s["face"] * SR) + len(c)] = c
    snaps *= np.clip(h, 0, 1) * 0.30
    for ch in (0, 1):
        fx[:, ch] += burn + flutter + snaps
    g = s["gust"]
    n = int(0.9 * SR)
    put(fx, g + 1.05, band(noise(n), 200, 1400) * np.sin(np.linspace(0, np.pi, n)) ** 2, 0.16, -0.5)       # the glove comes in
    n = int(1.3 * SR)
    put(fx, g + 3.15, band(noise(n), 350, 2300) * np.sin(np.linspace(0, np.pi, n) ** 1.0) ** 2.5, 0.10, 0.2)  # he breathes out
    # Black: the match has done its work. Kindling catches.
    d = BLACK + 0.55
    a = END - 0.55
    m = int(d * SR)
    rise = np.linspace(0, 1, m) ** 1.3
    put(fx, a, crackle(d, 34, 91, 1.5) * (0.25 + rise), 0.85, -0.25)
    put(fx, a, crackle(d, 26, 92, 1.5) * (0.25 + rise), 0.85, 0.3)
    put(fx, a, band(noise(m), 70, 620) * rise, 0.55)
    # Music: a cold open fifth, a gap when the flame almost dies, and a warm chord when it holds.
    f = s["face"]
    for freq, pan, lvl in ((73.42, -0.3, 0.017), (110.0, 0.3, 0.014)):
        put(music, 0, pad(freq, [(0, 0), (1.6, 1), (g + 0.45, 1), (g + 1.2, 0.15), (g + 2.0, 0.1), (g + 3.0, 0.8), (END - 0.6, 0.8), (END + 0.5, 0)]), lvl, pan)
    for at, freq, lvl in ((f + 0.35, 146.83, 0.16), (f + 1.20, 220.0, 0.16), (f + 1.95, 293.66, 0.15), (f + 2.75, 349.23, 0.13),
                          (g + 2.25, 146.83, 0.16), (g + 2.60, 220.0, 0.17), (g + 2.95, 369.99, 0.18), (g + 3.55, 440.0, 0.14),
                          (s["light"] + 0.10, 98.0, 0.17), (s["light"] + 0.55, 246.94, 0.14), (s["light"] + 1.20, 293.66, 0.13),
                          (s["light"] + 2.05, 73.42, 0.18), (s["light"] + 2.10, 369.99, 0.14), (s["light"] + 2.80, 587.33, 0.08)):
        put(music, at, string(freq, 3.2), lvl, rng.uniform(-0.35, 0.35))
    for freq, pan in ((146.83, -0.4), (185.0, 0.4), (220.0, 0.0)):
        put(music, 0, pad(freq, [(0, 0), (g + 2.2, 0), (g + 3.4, 1), (END - 0.8, 1), (END + 0.6, 0)]), 0.016, pan)
    n = int(1.9 * SR)
    room = noise(n * 2).reshape(n, 2) * np.exp(-np.arange(n) / SR / 0.42)[:, None]
    room = sosfilt(butter(1, [180, 5200], "band", fs=SR, output="sos"), room, axis=0)
    room /= np.sqrt((room ** 2).sum(0))
    wet = np.stack([fftconvolve(music[:, c] + 0.15 * fx[:, c], room[:, c])[:N] for c in (0, 1)], 1)
    mix = fx + music + wet * 0.38
    mix = sosfilt(butter(2, 32, "high", fs=SR, output="sos"), mix, axis=0)
    mix *= 0.82 / np.quantile(np.abs(mix), 0.9995)
    mix = np.tanh(mix * 1.05)
    fade = int(0.35 * SR)
    mix[-fade:] *= np.linspace(1, 0, fade)[:, None] ** 1.5
    (ROOT / "film").mkdir(exist_ok=True)
    wavfile.write(ROOT / "film" / "sound.wav", SR, (mix * 0.84 * 32767).astype(np.int16))
    for shot in ORDER:
        i, j = int(s[shot] * SR), int((s[shot] + LENGTH[shot]) * SR)
        print(f"{shot:7s} {20 * np.log10(np.sqrt((mix[i:j] ** 2).mean()) + 1e-9):6.1f} dB")
    print(f"black   {20 * np.log10(np.sqrt((mix[int(END * SR):] ** 2).mean())):6.1f} dB, {N / SR:.2f} s")


if __name__ == "__main__":
    main()
