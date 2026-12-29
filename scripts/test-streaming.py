"""DX12 streaming comparison against a fully editable loop."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def compare(studio, folder):
    def ask(op, reject=False, **fields):
        print(json.dumps(dict(op=op, **fields)), file=studio.stdin, flush=True)
        reply = json.loads(studio.stdout.readline())
        assert reply["ok"] != reject, reply
        return reply.get("data")

    ask("set_canvas_size", width=256, height=160)
    ask("add_plate", name="Grass")
    ask("apply", events=[dict(type="paint_grass", area=[25, 20, 110, 115], count=8,
                              group="grass", recipe=[4, 0, 0, 0, 2, 1, 0, 0])])
    ask("add_drawing", copy_of="drawing-1")
    ask("change_strokes", changes=[dict(do="move", group="grass", dx=62, dy=4)])
    before = ask("plates")
    opts = dict(count=3, looped=True, ease="both")
    ask("stream_film", out="frames", **opts)
    ask("stream_film", out="loop.mp4", **opts)
    assert (folder / "loop.mp4").stat().st_size > 0
    assert ask("plates") == before
    paths = sorted((folder/"frames").glob("*.png"))
    assert len(paths)==8
    originals = [p.read_bytes() for p in paths]
    assert len(set(originals))>=5
    ask("stream_film", out="frames", start_frame=5, reject=True, **opts)
    for p in paths[4:]:
        p.unlink()
    ask("stream_film", out="frames", start_frame=6, reject=True, **opts)
    paths[0].write_bytes(b"broken")
    ask("stream_film", out="frames", start_frame=5, reject=True, **opts)
    paths[0].write_bytes(originals[0])
    ask("stream_film", out="frames", start_frame=5, **opts)
    assert originals==[p.read_bytes() for p in paths]
    for a,b in [(1,2),(2,1)]:
        ask("add_in_betweens", **{"from":f"drawing-{a}","to":f"drawing-{b}","count":3,"ease":"both"})
    ask("render_film", out="editable")
    for p,data in zip(paths, originals):
        assert data==(folder/"editable"/p.name).read_bytes(),p
    print("Eight streamed frames match editable poses. Resume and plate restoration passed.")


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as tmp, subprocess.Popen(
            [str(Path(sys.argv[1]).resolve()), "--serve"], cwd=tmp,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as process:
        try:
            compare(process, Path(tmp))
        finally:
            process.stdin.close()
