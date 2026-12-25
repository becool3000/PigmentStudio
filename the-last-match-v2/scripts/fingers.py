"""Count the visible digits of every hand through the film: python fingers.py face,gust [step]"""
import sys

import scenes
from shots import sheet

step = int(sys.argv[2]) if len(sys.argv) > 2 else 5
for shot in sys.argv[1].split(","):
    f = scenes.face if shot in ("face", "gust") else scenes.hands
    for i in range(0, len(sheet(shot)), step):
        p = dict(sheet(shot)[i][1])
        p.pop("fire", None)
        if "power" in p:
            p["power"] = 1.5                        # whether a finger is there, not how dark the moment is
        print(shot, f"{i / 12:.2f}s", [(side, n, {k: v for k, v in seen.items() if v < 200}) for side, seen, n in f(check=True, **p)], flush=True)
