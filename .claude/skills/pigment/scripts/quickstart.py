"""Seven reproducible Pigment Studio lessons. Python 3.9+, standard library only."""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import subprocess


def locate(explicit):
    if explicit or os.getenv("PIGMENT_STUDIO"):
        return Path(explicit or os.environ["PIGMENT_STUDIO"]).resolve(strict=True)
    root = Path(__file__).resolve().parents[1]
    record = root / "studio.json"
    if record.exists():
        return Path(json.loads(record.read_text(encoding="utf8"))["studio"]).resolve(strict=True)
    for folder in (root, root.parent, Path.cwd(), Path.cwd() / "target/release"):
        exe = folder / "pigment-studio-ink.exe"
        if exe.is_file():
            return exe
    raise SystemExit("Specify --studio with the path to pigment-studio-ink.exe")


@contextmanager
def session(exe, folder, size=(256, 144)):
    with subprocess.Popen([str(exe), "--serve"], cwd=folder, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        def ask(op, **args):
            print(json.dumps(dict(op=op, **args)), file=proc.stdin, flush=True)
            line = proc.stdout.readline()
            if not line:
                raise RuntimeError(f"Studio closed during {op}")
            reply = json.loads(line)
            if not reply["ok"]:
                raise RuntimeError(f"{op}: {reply}")
            return reply.get("data")

        try:
            if size:
                ask("set_canvas_size", width=size[0], height=size[1])
            yield ask
        finally:
            proc.stdin.close()
    if proc.returncode:
        raise RuntimeError(f"Studio exited with {proc.returncode}")


def paint(ask, event):
    ask("plan_marks", events=[event])
    ask("bulk_apply", events=[event])


def patch(ask, recipe, x=0, y=0, scale=1, seed=0):
    paint(ask, dict(type="paint_recipe", recipe=recipe, offset=[x, y], scale=scale, seed=seed))


def save(ask, name):
    ask("render", out=name + ".png")
    ask("render", out=name + ".pigment")
    ask("save_recording", path=name + ".json.gz")


def landscape(exe, folder):
    with session(exe, folder, (256, 216)) as ask:
        patch(ask, "storm_clouds")
        paint(ask, dict(type="paint_texture", area=[0, 68, 256, 148], seed=21,
                        count=48, diameter=58, length=128, direction=0,
                        recipe=[0, 0, 0, 4, 2, 1, 0, 0]))
        patch(ask, "sunlit_water", y=72)
        mist = ask("get_recipe", id="distant_mist")["event"]["recipe"]
        for layer in mist["layers"]:
            layer.update(area=[0, 54, 256, 34], clip=False, count=10)
        patch(ask, mist)
        patch(ask, "salt_marsh_grass", y=126, scale=0.625)
        patch(ask, "salt_marsh_grass", x=128, y=144, scale=0.5, seed=29)
        save(ask, "inlet")


def palette(exe, folder):
    # Yellow, white, ultramarine, sienna, red. Each column starts with a pure pigment.
    rows = [
        ["10000", "01000", "00100", "00010", "00001"],
        ["40100", "04100", "00310", "10030", "20001"],
        ["43100", "02110", "03101", "03010", "03001"],
    ]
    with session(exe, folder, (500, 300)) as ask:
        for row, colors in enumerate(rows):
            for col, color in enumerate(colors):
                yellow, white, blue, sienna, red = map(int, color)
                paint(ask, dict(type="paint_texture", brush="flat", clean=True,
                                area=[col*100+8, row*100+8, 84, 84], clip=True,
                                recipe=[yellow, 0, 0, white, blue, sienna, red, 0],
                                count=30, direction=12, diameter=29, length=65, seed=42))
        save(ask, "mixes")


def make_loop(ask):
    ask("add_plate", name="Breeze")
    grass = ask("get_recipe", id="salt_marsh_grass")["event"]["recipe"]
    for layer, count in zip(grass["layers"], [10, 9, 5, 3]):
        layer.update(count=count, area=[60, 10, 120, 130], clip=False)
    patch(ask, grass, x=12, y=8)
    ask("add_drawing", copy_of="drawing-1")
    ask("change_strokes", changes=[dict(do="move", group="salt_marsh_grass", dx=14, dy=2)])
    ask("render", out="loop.pigment")


def stream(ask, out, start=1):
    options = dict(out=out, count=3, looped=True, ease="both", start_frame=start)
    report = ask("preflight_film", **options)
    if not report["ready"]:
        raise RuntimeError(report)
    ask("stream_film", **options)


def animation(exe, folder):
    with session(exe, folder, (288, 160)) as ask:
        make_loop(ask)
        stream(ask, "frames")
        frames = sorted((folder / "frames").glob("*.png"))
        if len(frames) != 8 or len({p.read_bytes() for p in frames}) < 5:
            raise RuntimeError("Expected eight frames with visible motion")


def resume(exe, folder):
    with session(exe, folder, (288, 160)) as ask:
        make_loop(ask)
    with session(exe, folder, None) as ask:
        ask("open_project", path="loop.pigment")
        ask("select_frame", plate="plate-1", frame=2)
        ask("change_strokes", changes=[dict(do="move", group="salt_marsh_grass", dx=-6, dy=3)])
        ask("render", out="continued.pigment")
        stream(ask, "continued")


def recover(exe, folder):
    animation(exe, folder)
    partial = folder / "partial"
    partial.mkdir()
    frames = sorted((folder / "frames").glob("*.png"))
    for frame in frames[:4]:
        shutil.copyfile(frame, partial / frame.name)
    with session(exe, folder, None) as ask:
        ask("open_project", path="loop.pigment")
        stream(ask, "partial", 5)
    for frame in frames:
        if frame.read_bytes() != (partial / frame.name).read_bytes():
            raise RuntimeError(f"Resume mismatch at {frame.name}")


def assets(exe, folder):
    paths = []
    with session(exe, folder) as ask:
        ask("render", out="blank.pigment")
        catalog = ask("list_recipes")
        for item in catalog["recipes"]:
            name = item["id"]
            patch(ask, name)
            save(ask, name)
            paths.append(name + ".png")
            ask("open_project", path="blank.pigment")
        ask("compare_sheet", paths=paths, out="library.png", max_edge=256)


def recipe(exe, folder):
    with session(exe, folder, (512, 144)) as ask:
        custom = ask("get_recipe", id="sunlit_water")["event"]["recipe"]
        custom["name"] = "Copper light"
        custom["layers"][2]["recipe"] = [2, 0, 0, 3, 0, 1, 1, 0]
        ask("save_recipe", path="copper.json", recipe=custom)
        event = ask("load_recipe", path="copper.json")["event"]
        paint(ask, event)
        paint(ask, dict(event, offset=[256, 0], seed=81))
        save(ask, "variations")


LESSONS = {fn.__name__: fn for fn in (landscape, palette, animation, resume, assets, recipe, recover)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lesson", choices=["all", *LESSONS])
    parser.add_argument("--studio")
    parser.add_argument("--out", type=Path, required=True, help="New output directory")
    args = parser.parse_args()
    studio = locate(args.studio)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    for name, run in LESSONS.items():
        if args.lesson in ("all", name):
            folder = out / name
            folder.mkdir()
            print(name, folder, flush=True)
            run(studio, folder)
