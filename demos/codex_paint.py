"""Codex App Server proof of concept for one paint pass and image review."""
import argparse
import json
from pathlib import Path
import queue
import subprocess
import sys
import threading
import time


class JsonProcess:
    def __init__(self, args, cwd):
        self.cwd = cwd
        self.process = subprocess.Popen(
            args, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            text=True, encoding="utf-8",
        )
        self.inbox = queue.Queue()
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        try:
            for line in self.process.stdout:
                self.inbox.put(json.loads(line))
        except (ValueError, OSError) as error:
            self.inbox.put(error)
        finally:
            self.inbox.put(None)

    def send(self, message):
        self.process.stdin.write(json.dumps(message) + "\n")
        self.process.stdin.flush()

    def receive(self, deadline):
        try:
            message = self.inbox.get(timeout=max(0, deadline - time.monotonic()))
        except queue.Empty:
            raise TimeoutError("Timed out waiting for a subprocess response.") from None
        if isinstance(message, KeyboardInterrupt):
            raise message
        if isinstance(message, Exception):
            raise RuntimeError(f"Invalid subprocess response: {message}")
        if message is None:
            raise RuntimeError("Subprocess closed its output.")
        return message

    def close(self):
        try:
            self.process.stdin.close()
        except OSError:
            pass
        try:
            self.process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        self.process.stdout.close()


TOOLS = [
    {
        "type": "function", "name": "paint_pass",
        "description": "Commit one named group of Pigment Studio brush strokes. Canvas: 512 x 512; x right, y down. Recipe order: yellow, phthalo blue, magenta, white, ultramarine, burnt sienna, cadmium red, bone black. Give coordinates inside the canvas. Optional material selects sheen independently of color; clean:false mixes into the existing brush load.",
        "inputSchema": {
            "type": "object", "additionalProperties": False, "required": ["name", "strokes"],
            "properties": {
                "name": {"type": "string", "minLength": 1, "maxLength": 100},
                "strokes": {
                    "type": "array", "minItems": 1, "maxItems": 16,
                    "items": {
                        "type": "object", "additionalProperties": False,
                        "required": ["recipe", "diameter", "points"],
                        "properties": {
                            "recipe": {"type": "array", "minItems": 8, "maxItems": 8,
                                       "items": {"type": "number", "minimum": 0, "maximum": 1}},
                            "material": {"anyOf": [
                                {"type": "string", "enum": ["matte", "eggshell", "satin", "semi_gloss", "gloss", "high_gloss"]},
                                {"type": "object", "additionalProperties": False,
                                 "required": ["reflection_strength", "roughness"],
                                 "properties": {"reflection_strength": {"type": "number", "minimum": 0, "maximum": 1},
                                                "roughness": {"type": "number", "minimum": 0, "maximum": 1}}}
                            ]},
                            "clean": {"type": "boolean", "default": True},
                            "diameter": {"type": "number", "minimum": 1, "maximum": 160},
                            "points": {"type": "array", "minItems": 1, "maxItems": 24,
                                       "items": {"type": "array", "minItems": 3, "maxItems": 3,
                                                 "items": {"type": "number"},
                                                 "description": "[x, y, pressure] where pressure is 0–1."}},
                        },
                    },
                },
            },
        },
    },
    {
        "type": "function", "name": "compare_canvas_reflections",
        "description": "Render the same canvas at multiple angles and compare reflection brightness. Returns PNG paths and mean/peak reflection luma.",
        "inputSchema": {
            "type": "object", "additionalProperties": False, "required": ["angles_deg"],
            "properties": {
                "angles_deg": {"type": "array", "minItems": 1, "maxItems": 16, "items": {
                    "type": "array", "minItems": 2, "maxItems": 2,
                    "items": {"type": "number", "minimum": -45, "maximum": 45},
                    "description": "Yaw and pitch in degrees.",
                }},
                "region": {
                    "type": "object", "additionalProperties": False,
                    "required": ["x", "y", "width", "height"],
                    "properties": {key: {"type": "integer", "minimum": 0 if key in ("x", "y") else 1}
                                   for key in ("x", "y", "width", "height")},
                },
            },
        },
    },
    {
        "type": "function", "name": "capture_canvas",
        "description": "Capture a Studio canvas PNG. The host supplies it as an image in the follow-up review turn.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
    },
]


class Studio:
    def __init__(self, process, live=False):
        self.process = process
        self.live = live
        self.sweep_count = 0
        if not live:
            self.request("set_canvas_size", width=512, height=512)
        state = self.request("ping")
        self.size = (state["width"], state["height"]) if live else (512, 512)
        self.revision = state["revision"]
        self.painted = False
        self.captured = False

    def request(self, op, **params):
        self.process.send(dict(op=op, **params))
        response = self.process.receive(time.monotonic() + 60)
        if not response["ok"]:
            raise RuntimeError(response["error"])
        return response["data"]

    def tool(self, name, args):
        if name == "paint_pass":
            if self.painted:
                raise ValueError("This prototype allows one committed paint pass per turn.")
            if not 1 <= len(args["strokes"]) <= 16:
                raise ValueError("Provide 1–16 strokes.")
            events = []
            for stroke in args["strokes"]:
                unknown = set(stroke) - {"recipe", "diameter", "points", "material", "clean"}
                if unknown:
                    raise ValueError("Unknown stroke fields: " + ", ".join(sorted(unknown)))
                if not 1 <= len(stroke["points"]) <= 24 or not 1 <= stroke["diameter"] <= 160:
                    raise ValueError("Invalid stroke dimensions.")
                mix = dict(type="set_mix", brush="round", recipe=stroke["recipe"], clean=stroke.get("clean", True))
                if "material" in stroke:
                    mix["material"] = stroke["material"]
                events.append(mix)
                events.append(dict(
                    type="stroke", surface="canvas", brush="round", diameter=stroke["diameter"],
                    round_pressure=True,
                    samples=[dict(x=x, y=y, pressure=pressure, timestamp_ms=16 * i)
                             for i, (x, y, pressure) in enumerate(stroke["points"])],
                ))
            data = self.request("apply_batch", id="codex-pass", name=args["name"],
                                expected_revision=self.revision, events=events)
            self.revision = data["revision"]
            self.painted = True
        elif name == "compare_canvas_reflections" and not self.live:
            self.sweep_count += 1
            data = self.request("tilt_sweep", out_dir=f"tilt-sweep-{self.sweep_count:02}",
                                max_edge=512, **args)
        elif name == "capture_canvas":
            data = self.request("capture", out="preview.png", max_edge=256)
            self.captured = self.painted
        else:
            raise ValueError("Unknown painting tool.")
        return {"success": True, "contentItems": [{"type": "inputText", "text": json.dumps(data)}]}


class CodexAdapter:
    def __init__(self, process, studio, stream_json=False):
        self.process = process
        self.studio = studio
        self.next_id = 0
        self.thread = None
        self.turn = None
        self.completed = None
        self.interrupted = False
        self.stream_json = stream_json

    def activity(self, message, preview=False):
        if self.stream_json:
            print(json.dumps({"text": message, "preview": preview}), flush=True)
        else:
            print(message, end="", flush=True)

    def send(self, method, params):
        self.next_id += 1
        self.process.send({"method": method, "id": self.next_id, "params": params})
        return self.next_id

    def dispatch(self, message):
        method = message.get("method")
        if method == "item/tool/call":
            args = message["params"]
            try:
                if self.interrupted or args["threadId"] != self.thread:
                    raise ValueError("Painting turn is inactive.")
                if self.turn is None:
                    self.turn = args["turnId"]
                if args["turnId"] != self.turn:
                    raise ValueError("Tool call belongs to a different turn.")
                result = self.studio.tool(args["tool"], args["arguments"])
                self.activity(
                    f"\nStudio {args['tool']} completed at revision {self.studio.revision}.\n",
                    preview=args["tool"] == "capture_canvas",
                )
            except (ValueError, KeyError, TypeError, RuntimeError, OSError) as error:
                result = {"success": False, "contentItems": [{"type": "inputText", "text": str(error)}]}
            self.process.send({"id": message["id"], "result": result})
        elif "id" in message and method:
            self.process.send({"id": message["id"], "error": {
                "code": -32601, "message": "This prototype supports Studio painting tools only.",
            }})
        elif method == "turn/started":
            self.turn = message["params"]["turn"]["id"]
        elif method == "turn/completed":
            self.completed = message["params"]["turn"]
        elif method == "item/agentMessage/delta":
            self.activity(message["params"]["delta"])

    def request(self, method, params, deadline):
        request_id = self.send(method, params)
        while True:
            message = self.process.receive(deadline)
            if message.get("id") == request_id and "method" not in message:
                if "error" in message:
                    raise RuntimeError(f"{method}: {message['error']}")
                return message["result"]
            self.dispatch(message)

    def paint(self, reference, prompt, model, deadline):
        self.request("initialize", {
            "clientInfo": {"name": "pigment_studio_prototype", "version": "0.1.0"},
            "capabilities": {"experimentalApi": True},
        }, deadline)
        self.process.send({"method": "initialized"})
        params = {
            "ephemeral": True, "sandbox": "read-only",
            "approvalPolicy": "never", "dynamicTools": [
                dict(tool, description=tool["description"].replace(
                    "512 x 512", f"{self.studio.size[0]} x {self.studio.size[1]}"))
                for tool in TOOLS
                if not self.studio.live or tool["name"] != "compare_canvas_reflections"
            ],
            "developerInstructions": (
                "Use only the supplied Pigment Studio tools. Interpret the reference image if supplied, make one "
                "named simplified paint pass using paint_pass, then inspect it with capture_canvas. "
                "Keep the pass small and summarize what you painted. Do not use shell commands."
            ),
        }
        if model is None:
            models = self.request("model/list", {}, deadline)["data"]
            image_models = [m for m in models if "image" in m.get("inputModalities", [])]
            if not image_models:
                raise RuntimeError("Codex did not advertise an image-capable model. Specify --model.")
            model = next((m for m in image_models if m.get("isDefault")), image_models[0])["id"]
        params["model"] = model
        self.thread = self.request("thread/start", params, deadline)["thread"]["id"]
        self.run_turn(prompt, reference, deadline)
        if not (self.studio.painted and self.studio.captured):
            raise RuntimeError("Codex finished without a committed paint pass and subsequent capture.")
        preview = self.studio.process.cwd / "preview.png"
        self.activity("\nReviewing the Studio capture:\n")
        comparison = " Compare it with the reference." if reference else ""
        self.run_turn("Review the attached canvas thumbnail. Describe one visible shape or edge."
                      + comparison + " Do not call tools.", preview, deadline)

    def run_turn(self, prompt, image, deadline):
        self.turn = None
        self.completed = None
        input_items = [{"type": "text", "text": prompt}]
        if image is not None:
            input_items.append({"type": "localImage", "path": str(image)})
        self.turn = self.request("turn/start", {
            "threadId": self.thread, "input": input_items,
        }, deadline)["turn"]["id"]
        while self.completed is None:
            self.dispatch(self.process.receive(deadline))
        if self.completed["status"] != "completed":
            raise RuntimeError(f"Codex turn {self.completed['status']}: {self.completed.get('error')}")

    def interrupt(self):
        self.interrupted = True
        if self.thread and self.turn and self.completed is None:
            self.request("turn/interrupt", {
                "threadId": self.thread, "turnId": self.turn,
            }, time.monotonic() + 5)
            deadline = time.monotonic() + 5
            while self.completed is None:
                self.dispatch(self.process.receive(deadline))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--codex", required=True, type=Path, help="Path to the Codex executable")
    parser.add_argument("--studio", required=True, type=Path, help="Path to pigment-studio-ink.exe")
    parser.add_argument("--reference", type=Path)
    parser.add_argument("--prompt")
    parser.add_argument("--live-stdin", action="store_true", help="Read a Studio panel request from stdin")
    parser.add_argument("--out", required=True, type=Path, help="New folder for the painting")
    parser.add_argument("--model")
    args = parser.parse_args()
    codex, studio = (p.resolve(strict=True) for p in (args.codex, args.studio))
    reference = args.reference.resolve(strict=True) if args.reference else None
    out = args.out.resolve()
    if args.live_stdin:
        request = json.loads(sys.stdin.buffer.raw.readline())
        if request.get("reference"):
            reference = Path(request["reference"]).resolve(strict=True)
        prompt = request["prompt"]
        studio_args = [studio, "live", "--session", request["session"]]
    else:
        if not args.prompt:
            parser.error("--prompt is required")
        out.mkdir()
        prompt = args.prompt
        studio_args = [studio, "--serve"]
    # Both processes start outside the repository in the output folder.
    painting = JsonProcess(studio_args, out)
    agent = None
    adapter = None
    try:
        agent = JsonProcess([codex, "app-server", "--listen", "stdio://"], out)
        if args.live_stdin:
            def listen_for_cancel():
                if sys.stdin.buffer.raw.readline().strip() in (b"cancel", b""):
                    agent.inbox.put(KeyboardInterrupt())
            threading.Thread(target=listen_for_cancel, daemon=True).start()
        adapter = CodexAdapter(agent, Studio(painting, args.live_stdin), args.live_stdin)
        adapter.paint(reference, prompt, args.model, time.monotonic() + 180)
        if not args.live_stdin:
            adapter.studio.request("save_recording", path="painting.json")
            adapter.studio.request("render", out="painting.pigment", mode="color")
            print(f"\nSaved {out / 'painting.pigment'}", flush=True)
    except (KeyboardInterrupt, TimeoutError):
        if adapter:
            try:
                adapter.interrupt()
            except (RuntimeError, TimeoutError, OSError):
                print("Could not confirm interruption before closing Codex.", file=sys.stderr)
        raise
    finally:
        if agent:
            agent.close()
        painting.close()


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, TimeoutError, OSError, KeyboardInterrupt) as error:
        print(f"Studio Codex adapter stopped: {error or 'interrupted'}", file=sys.stderr)
        sys.exit(1)
