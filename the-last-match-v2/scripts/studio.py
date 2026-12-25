"""One headless Pigment Studio session, with a log of everything that was sent."""
from __future__ import annotations

import json
import os
import subprocess
from pathlib import Path

EXE = os.environ.get("PIGMENT_STUDIO", r"D:\PigmentStudio\target\release\pigment-studio-ink.exe")


class Studio:
    def __init__(self, folder):
        self.dir = Path(folder)
        self.dir.mkdir(parents=True, exist_ok=True)
        self.err = open(self.dir / "studio.log", "w", encoding="utf-8")
        self.log = open(self.dir / "requests.jsonl", "w", encoding="utf-8")
        self.p = subprocess.Popen([EXE, "--serve"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=self.err, text=True, encoding="utf-8", cwd=self.dir)
        self.warnings = {}

    def send(self, req):
        line = json.dumps(req, separators=(",", ":"))
        self.p.stdin.write(line + "\n")
        self.p.stdin.flush()
        reply = self.p.stdout.readline()
        if not reply:
            raise RuntimeError(f"Studio exited on {req['op']}, see {self.err.name}")
        reply = json.loads(reply)
        if reply.get("ok") is False or "error" in reply:
            raise RuntimeError(f"{req['op']}: {reply}")
        self.log.write(line + "\n")
        for w in (reply.get("data") or {}).get("warnings") or []:
            w = json.dumps(w)[:160]
            self.warnings[w] = self.warnings.get(w, 0) + 1
        return reply

    def apply(self, events):
        chunk, n = [], 0
        for e in events:
            k = len(e.get("samples", ()))
            if chunk and (len(chunk) == 64 or n + k > 2000):
                self.send({"op": "apply", "events": chunk})
                chunk, n = [], 0
            chunk.append(e)
            n += k
        if chunk:
            self.send({"op": "apply", "events": chunk})

    def close(self):
        self.p.stdin.close()
        try:
            self.p.wait(20)
        except subprocess.TimeoutExpired:
            self.p.kill()
        self.err.close()
        self.log.close()

    __enter__ = lambda self: self
    __exit__ = lambda self, *a: self.close()


def mix(hexes):
    """Recipes measured by Studio for the given colours, in order."""
    out = []
    for i in range(0, len(hexes), 40):
        text = subprocess.check_output([EXE, "mix", *hexes[i:i + 40]], text=True, encoding="utf-8")
        out += [json.loads(l) for l in text.splitlines() if l.strip()]
    return out
