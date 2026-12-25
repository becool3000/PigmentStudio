"""Key still: the face in match light."""
import sys
import time
import numpy as np
from pathlib import Path
from painter import *

ROOT = Path(__file__).resolve().parents[1]
W, H = 2048, 1152


def ready(name, W=W, H=H):
    z = np.load(ROOT / "refs" / f"{name}.npz")
    k = (H / z["img"].shape[0], W / z["img"].shape[1])
    fit = lambda a, o: zoom(a, k + (1,) * (a.ndim - 2), order=o)
    r = {"ref": np.clip(fit(z["img"], 1), 0, 1), "mat": fit(z["mat"], 0), "normal": fit(z["normal"], 1),
         "depth": fit(z["depth"], 0)}
    if "img_unlit" in z:
        r["unlit"] = np.clip(fit(z["img_unlit"], 1), 0, 1)
        r["flame"] = np.clip(fit(z["flame"], 1), 0, 1)
    if "course" in z:
        r["course"] = fit(z["course"], 0)
    if "irises" in z:
        r["irises"] = z["irises"] * k[0]
    if "wick" in z:
        r["wick"] = z["wick"] * k[0]
    return r


if __name__ == "__main__":
    t = time.time()
    r = ready("face")
    ref = r["unlit"]
    lab = rgb2lab(ref)
    detail = 0.25 + (r["mat"] >= 0) * 1.0
    pal = Palette(lab[::3, ::3], 40, weight=detail[::3, ::3])
    print("worst mix", pal.worst)
    with Studio(ROOT / "stills" / "face") as s:
        s.send({"op": "set_canvas_size", "width": W, "height": H})
        p = Painter(s, W, H)
        p.ground(ref, pal=pal)
        p.look("pass0")
        kw = dict(regions=r["mat"], normal=r["normal"])
        p.pass_(ref, pal, 80, "filbert", 5, name="block", **kw)
        p.look("pass1")
        p.pass_(ref, pal, 40, "filbert", 5, name="form", **kw)
        p.look("pass2")
        p.pass_(ref, pal, 20, "filbert", 6, name="detail", correct=0.3, **kw)
        p.look("pass3")
        print("error", p.error(ref), "time", time.time() - t, s.warnings)
