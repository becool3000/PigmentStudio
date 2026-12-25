"""Model and light a shot, count the fingers, save the reference: python refs.py face|hands|wide"""
import sys
from pathlib import Path

import numpy as np
import scenes

KEEP = ("img", "img_unlit", "mat", "depth", "normal", "flame", "wick", "course", "irises")
name = sys.argv[1]
if name in ("face", "hands"):
    for side, seen, n in getattr(scenes, name)(check=True):
        print(name, side, "hand:", n, "digits visible", seen)
        assert n == 5, "a finger is hidden"
b = getattr(scenes, name)(W=1366, H=768)
out = Path(__file__).resolve().parents[1] / "refs"
out.mkdir(exist_ok=True)
np.savez(out / f"{name}.npz", **{k: np.asarray(b[k], np.int32 if k == "mat" else np.float32) for k in KEEP if b.get(k) is not None})
