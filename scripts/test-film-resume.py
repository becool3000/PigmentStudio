"""Exercise two real DX12 --serve sessions against the same native project."""
import json
import subprocess
import sys
import tempfile
from contextlib import contextmanager
from pathlib import Path


@contextmanager
def session(exe, folder):
    with subprocess.Popen([exe, "--serve"], cwd=folder, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as studio:
        def ask(op, error=None, **fields):
            print(json.dumps(dict(op=op, **fields)), file=studio.stdin, flush=True)
            result = json.loads(studio.stdout.readline())
            if error is not None:
                assert not result["ok"] and error in result["error"], result
            else:
                assert result["ok"], result
                return result["data"]
        try:
            yield ask
        finally:
            studio.stdin.close()
            assert studio.wait(timeout=60) == 0


def check(exe, folder):
    grass = dict(type="paint_grass", area=[15, 14, 95, 99], count=8,
                 group="grass", recipe=[4, 0, 0, 0, 2, 1, 0, 0])
    with session(exe, folder) as ask:
        ask("set_canvas_size", width=256, height=160)
        assert ask("plates")["drawing_memory"]["used_bytes"] == 0
        ask("apply", events=[dict(grass, seed=17)])
        ask("render", out="board.pigment")
        ask("render", out="board.png")
        ask("add_plate", name="Wind")
        ask("apply", events=[grass])
        ask("change_plate", plate="plate-1", offset=[-3, 2])
        ask("add_drawing", copy_of="drawing-1")
        ask("change_drawing", drawing="drawing-2", hold=2, offset=[44, -1])
        ask("change_film", fps=16)
        ask("set_camera", keys=[dict(frame=1), dict(frame=3, zoom=1.1)])
        before = ask("plates")
        mem = before["drawing_memory"]
        assert mem["used_bytes"] > 0
        assert mem["remaining_bytes"] + mem["used_bytes"] == mem["limit_bytes"] == 3 << 30
        ask("change_plate", plate="plate-1", offset=[0.5, 2], error="offset[0]")
        ask("change_drawing", drawing="drawing-2", offset=[1, -2.5], error="offset[1]")
        assert before == ask("plates")
        ask("render_film", out="original")
        ask("render", out="film.pigment")

    with session(exe, folder) as ask:
        after = ask("open_project", path="film.pigment")
        assert after == ask("plates")
        for field in before.keys() - {"revision"}:
            assert before[field] == after[field], (field, before[field], after[field])
        (folder / "bad.pigment").write_bytes(b"truncated")
        ask("open_project", path="bad.pigment", error="")
        assert ask("plates") == after
        ask("render_film", out="reopened")
        original = sorted((folder / "original").glob("*.png"))
        assert len(original) == 3
        for source in original:
            assert source.read_bytes() == (folder / "reopened" / source.name).read_bytes()
        ask("select_frame", plate="plate-1", frame=1)
        ask("change_strokes", changes=[dict(do="move", group="grass", dx=24, dy=5)])
        ask("apply", events=[dict(grass, seed=83)])
        ask("select_frame", plate="plate-1", frame=2)
        ask("render", out="continued.pigment")
        ask("load_project", path="continued.pigment")
        ask("render_film", out="edited")
        assert original[0].read_bytes() != (folder / "edited" / original[0].name).read_bytes()
        assert original[1].read_bytes() == (folder / "edited" / original[1].name).read_bytes()
        ask("open_project", path="board.pigment")
        ask("render", out="again.png")
        assert (folder / "board.png").read_bytes() == (folder / "again.png").read_bytes()
        print("Memory, offsets, native resume, frame edits and plain project passed.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(str(Path(sys.argv[1]).resolve()), Path(tmp))
