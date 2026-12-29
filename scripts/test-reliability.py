"""DX12 crash recovery and cooperative cancellation using real --serve processes."""
import json
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def start(exe, root):
    return subprocess.Popen([exe, "--serve"], cwd=root, text=True,
                            stdin=subprocess.PIPE, stdout=subprocess.PIPE)


def send(proc, op, **args):
    print(json.dumps(dict(op=op, **args)), file=proc.stdin, flush=True)


def reply(proc, code=None):
    r = json.loads(proc.stdout.readline())
    if code:
        assert not r["ok"] and r["error"] and r["details"]["code"] == code, r
        return r["details"]
    assert r["ok"], r
    return r["data"]


def ask(proc, op, **args):
    send(proc, op, **args)
    return reply(proc)


def wait_for(check, seconds=30):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if check():
            return
        time.sleep(.025)
    raise AssertionError("Timed out waiting for Studio")


def cancel(proc, root, name, **request):
    progress = root / name / "progress.json"
    send(proc, "run_job", directory=name, request=request)
    def underway():
        try:
            state = json.loads(progress.read_text())
            if state["status"] in {"failed", "completed"}:
                raise AssertionError((name, state, proc.stdout.readline()[:600]))
            return state["completed"] > 0 and state["status"] == "running"
        except (FileNotFoundError, PermissionError):
            return False
    wait_for(underway)
    (root / name / "cancel").touch()
    reply(proc, "cancelled")
    result = json.loads(progress.read_text())
    assert result["status"] == "cancelled" and 0 < result["completed"] < result["total"], result
    return result["completed"]


def check(exe, root):
    grass = dict(type="paint_grass", area=[14, 18, 140, 109], group="grass",
                 count=8, recipe=[4, 0, 0, 0, 2, 1, 0, 0])
    with start(exe, root) as p:
        try:
            ask(p, "set_canvas_size", width=256, height=160)
            assert not ask(p, "session_info")["autosave"]["enabled"]
            send(p, "change_plate", plate="board", offset=[4, 1.5])
            assert reply(p, "invalid_field")["field"] == "offset[1]"
            send(p, "bulk_apply", events=[grass, dict(grass, diameter=650)])
            detail = reply(p, "invalid_field")
            assert detail["field"] == "events[1].diameter" and detail["received"] == 650
            send(p, "set_autosave", enabled=True, keep=0)
            assert reply(p, "invalid_field")["field"] == "keep"
            ask(p, "add_plate", name="Wind")
            ask(p, "apply", events=[grass])
            ask(p, "add_drawing", copy_of="drawing-1")
            ask(p, "change_strokes", changes=[dict(do="move", group="grass", dx=33, dy=2)])
            ask(p, "render", out="original.png")
            settings = ask(p, "set_autosave", enabled=True, interval_seconds=1, keep=2)
            run = root / settings["run"]
            wait_for(lambda: len(list(run.glob("*.pigment"))) == 1)
            first = ask(p, "autosave_now")
            last = ask(p, "autosave_now")
            assert first["latest"] != last["latest"]
            assert len(list(run.glob("*.pigment"))) == 2
        finally:
            p.kill()
    with start(exe, root) as p:
        try:
            assert ask(p, "session_info")["latest_recovery"]
            files = ask(p, "list_recovery")["snapshots"]
            assert len(files) == 2
            state = ask(p, "open_project", path=files[0]["path"])
            assert state["frames"] == 2
            ask(p, "render", out="restored.png")
            assert (root / "original.png").read_bytes() == (root / "restored.png").read_bytes()
            cancel(p, root, "stream", op="stream_film", out="sequence", count=60, looped=True)
            assert state == ask(p, "plates")
            ask(p, "change_drawing", drawing="drawing-2", hold=300)
            send(p, "run_job", directory="reader", request=dict(op="render_film", out="held.gif"))
            progress = root / "reader/progress.json"
            wait_for(progress.exists)
            with progress.open():
                time.sleep(.15)
            reply(p)
            assert json.loads(progress.read_text())["status"] == "completed"
            cancel(p, root, "movie", op="render_film", out="cancelled.gif")
            assert not (root / "cancelled.gif").exists()
            n = ask(p, "session_info")["events"]
            events = [dict(grass, seed=i, count=80) for i in range(10)]
            done = cancel(p, root, "paint", op="bulk_apply", events=events)
            assert ask(p, "session_info")["events"] == n + done
            ask(p, "run_job", directory="success", request=dict(op="apply", events=[grass]))
            assert json.loads((root / "success/progress.json").read_text())["status"] == "completed"
            ask(p, "save_recording", path="repeat.json")
            recording = json.loads((root / "repeat.json").read_text())
            recording["events"] *= 40
            (root / "repeat.json").write_text(json.dumps(recording))
            prior = ask(p, "plates")
            cancel(p, root, "replay", op="load_recording", path="repeat.json")
            after = ask(p, "plates")
            assert prior["back_to_front"] == after["back_to_front"]
            ask(p, "set_autosave", enabled=True, directory="custom")
            ask(p, "autosave_now")
            ask(p, "set_autosave", enabled=False)
            assert len(ask(p, "list_recovery", directory="custom")["snapshots"]) == 1
            assert len(ask(p, "list_recovery")["snapshots"]) == 2
            ask(p, "set_autosave", enabled=True, directory="shutdown", interval_seconds=3600)
            ask(p, "open_project", path=files[0]["path"])
            assert ask(p, "session_info")["autosave"]["dirty"]
        finally:
            p.stdin.close()
    assert p.returncode == 0
    assert len(list((root / "shutdown").glob("studio-*/*.pigment"))) == 1
    print("Idle save, rotation, crash recovery, diagnostics and job controls passed.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(str(Path(sys.argv[1]).resolve()), Path(tmp))
