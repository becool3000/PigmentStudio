"""Does paint move where nothing should? Compare neighbouring drawings where the model did not change."""
import sys

import numpy as np
from skimage.color import rgb2lab

from optics import blur, read, resize
from shots import ROOT, sheet

for shot in sys.argv[1].split(","):
    ks = list(dict.fromkeys(k for k, _ in sheet(shot)))
    rows, last = [], None
    for i, k in enumerate(ks):
        z = np.load(ROOT / "refs/anim" / shot / f"{k}.npz")
        m = rgb2lab(z["img_unlit"] if "img_unlit" in z.files else z["img"])
        p = rgb2lab(resize(read(ROOT / "frames" / shot / f"{k}.png", "RGB"), 1024, 576))
        if last is not None:
            still = blur(np.sqrt(((m - last[0]) ** 2).sum(-1)), 6) < 0.8
            d = np.sqrt(((p - last[1]) ** 2).sum(-1))
            rows.append((i + 1, still.mean(), d[still].mean() if still.sum() > 5000 else 0, d[~still].mean()))
        last = (m, p)
    r = np.array(rows)
    print(shot, "still area %.0f%%, paint change there %.2f on average, worst %.2f at drawing %d; where things move %.1f"
          % (100 * r[:, 1].mean(), r[r[:, 1] > 0.02, 2].mean(), r[:, 2].max(), r[r[:, 2].argmax(), 0], r[:, 3].mean()), flush=True)
