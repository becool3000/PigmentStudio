"""DX12 safeguards. Run beside test-film-resume.py with the Studio executable."""
import runpy
import sys
import tempfile
from pathlib import Path

session = runpy.run_path(str(Path(__file__).with_name("test-film-resume.py")))["session"]


def check(ask, folder):
    def probe(ready, **fields):
        result = ask("preflight_film", **fields)
        assert result["ready"] is ready, result
        return result

    ask("set_canvas_size", width=256, height=160)
    info = ask("session_info")
    assert info["gpu"] and info["canvas"]["height"] == 160
    assert "preflight_film" in info["operations"]
    assert probe(False, out="single.gif")["errors"]
    proposed = probe(False, format="mp4", frames=240, fps=24)
    assert proposed["planning_only"] and proposed["export"]["frames"] == 240, proposed
    ask("add_plate", name="Reeds")
    ask("apply", events=[dict(type="paint_grass", area=[15, 14, 95, 99],
                              count=8, group="grass", recipe=[4, 0, 0, 0, 2, 1, 0, 0])])
    estimate = ask("estimate_film", additional_drawings=1)
    assert estimate["likely_to_fit"]
    assert not ask("estimate_film", additional_drawings=600)["likely_to_fit"]
    assert not ask("estimate_film", additional_drawings=4294967295)["likely_to_fit"]
    ask("add_drawing", copy_of="drawing-1")
    ask("change_strokes", changes=[dict(do="move", group="grass", dx=32, dy=2)])
    state = ask("plates")
    used = state["drawing_memory"]["used_bytes"]
    assert 0 < used <= estimate["estimated_bytes"]
    print(info["gpu"], "forecast", estimate["estimated_bytes"], "actual", used)
    assert probe(True, out="shot.mp4", repeat=3)["export"]["output_frames"] == 6
    opts = dict(count=3, looped=True, ease="both", out="frames")
    report = probe(True, **opts)
    assert report["export"]["frames"] == 8
    assert report["export"]["available_disk_bytes"] > 0
    assert probe(True, out="clear", transparent=True)["warnings"]
    for invalid in [dict(out="bad.mp4", transparent=True), dict(out="bad.gif", count=0),
                    dict(out="bad.zip"), dict(out="bad.gif", repeat=2),
                    dict(out="bad.gif", count=2, start_frame=2)]:
        assert probe(False, **invalid)["errors"]
    assert state == ask("plates")
    assert not list(folder.iterdir()), list(folder.iterdir())
    ask("stream_film", **opts)
    probe(False, **opts)
    for path in sorted((folder / "frames").glob("*.png"))[4:]:
        path.unlink()
    assert probe(True, start_frame=5, **opts)["export"]["frames_to_write"] == 4
    (folder / "frames" / "frame-0002.png").write_bytes(b"bad")
    probe(False, start_frame=5, **opts)
    ask("set_camera", keys=[dict(frame=1), dict(frame=3, x=30)])
    probe(False, out="stream.gif", count=3)
    assert probe(True, out="camera.gif")["warnings"]
    (folder / "taken.mp4").write_bytes(b"original")
    probe(False, out="taken.mp4")
    assert (folder / "taken.mp4").read_bytes() == b"original"
    print("Film safeguards passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp, session(str(Path(sys.argv[1]).resolve()), tmp) as ask:
        check(ask, Path(tmp))
