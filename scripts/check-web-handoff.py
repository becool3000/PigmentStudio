"""Check the browser recovery fixture against Windows and reopen the project."""
import json
import subprocess
from pathlib import Path
from PIL import Image, ImageChops

app = "target/release/pigment-studio-ink.exe"
source = Path("target/web-handoff.json")
project = "target/native-handoff.pigment"
png = "target/native-handoff.png"
for output in (png, project):
    subprocess.run([app, "--render", source, "--out", output], check=True)
with Image.open(png) as native, Image.open("target/web-handoff.png") as web:
    assert native.size == web.size == (512, 512)
    extrema = ImageChops.difference(native, web).getextrema()
    assert max(high for _, high in extrema) <= 1, extrema
request = json.dumps({"op": "open_project", "path": project})
reply = subprocess.run([app, "--serve"], input=request + "\n", text=True,
                       stdout=subprocess.PIPE, check=True)
result = json.loads(reply.stdout)
assert result["ok"] and result["data"]["back_to_front"][0]["strokes"] == 2
print("Windows handoff passed", extrema)
