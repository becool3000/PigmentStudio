"""The few image operations the compositor needs."""
import numpy as np
from numba import njit, prange
from PIL import Image
from scipy.ndimage import gaussian_filter


def read(path, mode):
    with Image.open(path) as im:
        return np.asarray(im.convert(mode), np.float32) / 255


def blur(a, s):
    return gaussian_filter(a, (s, s, 0) if a.ndim == 3 else s, mode="nearest", truncate=3)


@njit(parallel=True, fastmath=True, cache=True)
def _warp(src, a, b, c, d, e, f, W, H, clamp):
    h, w, n = src.shape
    out = np.zeros((H, W, n), np.float32)
    for j in prange(H):
        for i in range(W):
            x, y = a * i + b * j + c, d * i + e * j + f
            if clamp:
                x, y = min(max(x, 0.0), w - 1.001), min(max(y, 0.0), h - 1.001)
            elif not (0 <= x < w - 1 and 0 <= y < h - 1):
                continue
            ix, iy = int(x), int(y)
            u, v = x - ix, y - iy
            for k in range(n):
                out[j, i, k] = (src[iy, ix, k] * (1 - u) + src[iy, ix + 1, k] * u) * (1 - v) + (src[iy + 1, ix, k] * (1 - u) + src[iy + 1, ix + 1, k] * u) * v
    return out


def warp(src, M, W, H, clamp=False):
    """M carries source points to where they land."""
    one = src.ndim == 2
    A = np.linalg.inv(np.vstack([M, [0, 0, 1]]).astype(np.float64))
    out = _warp(np.ascontiguousarray(src[..., None] if one else src, dtype=np.float32), *A[0], *A[1], W, H, clamp)
    return out[..., 0] if one else out


def resize(a, W, H):
    return warp(a, np.array([[W / a.shape[1], 0, 0], [0, H / a.shape[0], 0]]), W, H, True)


@njit(parallel=True, fastmath=True, cache=True)
def slide(sheet, ox, oy, mirror):
    """A sheet that wraps around, moved by any distance, also between pixels."""
    h, w, n = sheet.shape
    out = np.empty_like(sheet)
    fx, fy = np.floor(ox), np.floor(oy)
    u, v = np.float32(ox - fx), np.float32(oy - fy)
    sx, sy = int(fx), int(fy)
    for j in prange(h):
        y1 = (j - sy) % h
        y0 = (y1 - 1) % h
        for i in range(w):
            x1 = (i - sx) % w
            x0 = (x1 - 1) % w
            t = w - 1 - i if mirror else i
            for k in range(n):
                out[j, t, k] = (sheet[y1, x1, k] * (1 - u) + sheet[y1, x0, k] * u) * (1 - v) + (sheet[y0, x1, k] * (1 - u) + sheet[y0, x0, k] * u) * v
    return out
