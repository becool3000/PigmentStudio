"""Verify that the /pigment helper preserves the session on a failed native save."""
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def check(root, exe):
    helper = Path(__file__).resolve().parents[1] / ".claude/skills/pigment/scripts/studio.py"

    def call(command, request=None, success=True):
        r = subprocess.run([sys.executable, helper, command], cwd=root, text=True,
                           env=dict(os.environ, PIGMENT_STUDIO=exe),
                           input=json.dumps(request) if request else "",
                           capture_output=True, timeout=120)
        assert (r.returncode == 0) == success, (command, r.stdout, r.stderr)
        if request:
            return json.loads(r.stdout)["data"]
        return r.stdout + r.stderr

    call("start")
    try:
        call("send", dict(op="set_canvas_size", width=160, height=128))
        result = call("send", dict(op="set_autosave", enabled=True, interval_seconds=3600))
        run = root / result["run"]
        assert run.resolve().is_relative_to(root.resolve())
        # Remove only this test's empty recovery directory to simulate an unavailable drive.
        run.rmdir()
        assert "Backup failed" in call("stop", success=False)
        assert call("send", dict(op="session_info"))["autosave"]["error"]
        run.mkdir()
        call("stop")
        assert len(list(run.glob("*.pigment"))) == 1
    finally:
        info = root / ".pigment-session/session.json"
        for _ in range(100):
            if not info.exists():
                break
            time.sleep(.05)
        if info.exists():
            call("send", dict(op="set_autosave", enabled=False))
            call("stop")
        log = root / ".pigment-session/studio.log"
        for _ in range(200):
            if "Studio exit code" in log.read_text():
                break
            time.sleep(.05)
        assert "Studio exit code 0" in log.read_text()
    print("Failed backup kept the helper alive. Retry saved and closed cleanly.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp), str(Path(sys.argv[1]).resolve()))
