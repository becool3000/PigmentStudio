"""Exercise the standalone portrait protocol with small DX12 brush samples."""
import argparse
import json
from pathlib import Path
import subprocess


def request(app, op, **fields):
    print(json.dumps(dict(op=op, **fields)), file=app.stdin, flush=True)
    reply = json.loads(app.stdout.readline())
    if not reply["ok"]:
        raise RuntimeError(reply)
    return reply["data"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("studio", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--mp4", action="store_true")
    args = parser.parse_args()
    exe = args.studio.resolve()
    out = args.out.resolve()
    workflow = json.loads(subprocess.check_output(
        [exe, "workflows", "describe", "layered-portrait", "--json"]
    ))["workflow"]
    stages = workflow["checkpoints"]
    assert len(stages) == 12
    for start, stop in [(0, 6), (6, 12)]:
        with subprocess.Popen([exe, "--serve"], stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, text=True) as app:
            if start == 0:
                request(app, "set_canvas_size", width=256, height=320)
                state = request(app, "workflow_start", workflow=workflow["id"], out=str(out))
            else:
                state = request(app, "workflow_resume", out=str(out))
                restored = out / "restored.png"
                request(app, "capture", out=str(restored))
                assert restored.read_bytes() == (out / "06-chiaroscuro/preview.png").read_bytes()
            for i in range(start, stop):
                stage = stages[i]["id"]
                assert state["next"]["id"] == stage
                for j in range(2):
                    events = []
                    if i == 4 and j == 0:
                        events.append({"type": "clear_sketch"})
                    if i in (5, 8, 9) and j == 0:
                        events.append({"type": "dry_canvas"})
                    if i >= 4:
                        events.append(dict(type="set_mix", brush="round", clean=True,
                                           recipe=[0, 0, 0, i/12, 0, 1-i/12, 0, 0]))
                    events.append(dict(type="stroke", brush="round", surface="canvas",
                                       diameter=18, charcoal=i < 4,
                                       samples=[dict(x=x, y=24+i*24+j*6, pressure=.8,
                                                     timestamp_ms=k*16)
                                                for k, x in enumerate([30+j*90, 104+j*90])]))
                    request(app, "apply", events=events)
                    if j == 0:
                        request(app, "workflow_frame")
                state = request(app, "workflow_checkpoint", stage=stage, notes="Sample strip")
                directory = out / f"{i+1:02}-{stage}"
                for file in ("painting.pigment", "preview.png", "recording.json", "stage.json"):
                    assert (directory / file).stat().st_size > 0
                print(stage, state["events"], flush=True)
            if stop == len(stages):
                request(app, "workflow_finish", mp4=args.mp4)
            app.stdin.close()
    replay = out / "replay.png"
    subprocess.run([exe, "--render", out / "recording.json", "--out", replay], check=True)
    assert replay.read_bytes() == (out / "12-finish/preview.png").read_bytes()


if __name__ == "__main__":
    main()
