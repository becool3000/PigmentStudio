# Pigment Studio Recording & Headless CLI Reference

The [recipe lesson](QUICKSTART.md) saves both reusable layer definitions and expanded brush events. Preserve the JSON recipe to change its seed later.

See [Procedural painting](PROCEDURAL_PAINTING.md) for seven seeded oil tools, save_recipe, load_recipe and reusable layered paint_recipe events. Use `guide PROCEDURAL_PAINTING.md` from Studio.

In 0.7.1, [Batch production](BATCH_PRODUCTION.md) documents bulk_apply and the separate resumable --production manifest. The recording format and --batch interface remain unchanged.

Use `pigment-studio-recording-v3` for new Direct3D 12 recordings. Each oil brush keeps its own paint and uses v0.3.2+ swept-capsule stepping (`mop_sweep` included). The [recording schema](recording-v1.schema.json) also covers `v1` and `v2`: `v1` replays with shared Round/Flat reservoirs (`legacy_reservoir: true`) and fine sweep stepping (`legacy_sweep: true`), while `v2` replays with `legacy_sweep: true` so older recordings remain pixel-faithful. Optional top-level `canvas_width` and `canvas_height` (`128..=4096`, defaulting to `1024`) set the canvas dimensions.

## Headless CLI Commands

### Built-in discovery and first stroke

```powershell
pigment-studio-ink.exe --help
pigment-studio-ink.exe capabilities --json
pigment-studio-ink.exe example stroke --out first-stroke
```

Run the executable from any working directory. Help and capability discovery work without initializing Direct3D. The capability response includes a versioned JSON envelope, the embedded recording schema, pigment recipes and rack slots, and a sequence of requests for a persistent `--serve` session. The example creates a new output directory with `stroke.json` and `stroke.png`. It mixes Hansa Yellow, Phthalo Blue, and Titanium White, then replays a pressure-shaped Round stroke through DX12. If rendering fails, the recording remains available to retry with `--render`.

### Open a file in the workbench

```powershell
pigment-studio-ink.exe open "C:\Art\Portrait.pigment"
pigment-studio-ink.exe open "C:\Art\Portrait Reference.png"
```

Each invocation opens a new window. A `.pigment` file opens as an editable project. A PNG opens on the reference layer of a blank canvas. Paths can be absolute or relative to the CLI working directory. The process runs until its window closes. To launch it from PowerShell and get the prompt back immediately, use `Start-Process -FilePath pigment-studio-ink.exe -ArgumentList 'open "C:\Art\Portrait.pigment"'`.

### Codex App Server prototype

The optional Python prototype in `demos/codex_paint.py` takes a prompt and an image, starts an ephemeral Codex conversation, and paints on a new headless Studio canvas. It requires Python, the built Studio executable, and a signed-in Codex executable with App Server support. The two processes use the new output directory as their working directory.

```powershell
python demos/codex_paint.py --codex "C:\Tools\codex.exe" --studio "C:\Art\pigment-studio-ink.exe" --reference "C:\Art\Reference.png" --out "C:\Art\Codex Study" --prompt "Block in the head and shadow as one broad paint pass."
```

The adapter sends the reference to the configured Codex model. It streams response text and successful Studio tool activity, allows one committed paint pass, and supplies the PNG thumbnail as a local image in a follow-up review turn. The output folder contains `preview.png`, `painting.json`, and `painting.pigment` on success. Ctrl+C requests interruption of the active Codex turn before closing both child processes. Use `--model` to select an image-capable model explicitly.

The prototype uses App Server's experimental dynamic tool interface. Its tools call Studio's existing batch and capture operations. Provider-specific conversation handling lives in the demo.

### Codex in the workbench

Open **Codex** in the toolbar, optionally add a reference, and send a paint request. Studio starts a fresh Codex conversation for each request, attaches it to the current canvas, and returns the brush after the pass and image review. The panel streams Codex text and Studio tool activity and shows the captured canvas thumbnail. The toolbar's Pause and Cancel controls manage the active run. Completed passes can be undone after the handoff.

This optional panel uses Python 3 on PATH and a signed-in Codex CLI with App Server support. Studio looks for the Windows npm installation or `codex.exe` on PATH. Set `PIGMENT_CODEX_EXE` before launching Studio or use **Choose Codex executable** to override it. Studio uses a temporary working folder and embeds the adapter script. Files sent to Codex include the selected reference, if any, and the canvas thumbnail for review.

### Painting guide and color recipes

```powershell
pigment-studio-ink.exe guide
pigment-studio-ink.exe mix "#c89878" "#3a4a60"
```

`guide` prints the [painting guide](PAINTING_GUIDE.md) embedded in the executable. `mix` prints one JSON line per color with the closest recipe for `set_mix`, the color it paints and a perceptual `difference`. A difference of about 2 is just noticeable. A `note` appears when the pigments cannot reach the target. The prediction is for an opaque layer in the flat view. Both commands work without Direct3D.

### Traditional painting workflows

```powershell
pigment-studio-ink.exe workflows list
pigment-studio-ink.exe workflows describe portrait
pigment-studio-ink.exe workflows describe portrait --json
```

Add `--json` to list or describe for versioned, machine-readable output. Workflow discovery also appears in `capabilities --json` and works without Direct3D. The built-in portrait workflow guides construction and monochromatic values, color and form, and details and correction. Each checkpoint includes steps, Studio tools, and review questions. For the first checkpoint, export a regular color PNG and compare the underpainting to the reference at thumbnail size.

### Single or Multi-Mode Render
```powershell
pigment-studio-ink.exe --render strokes.json --out out_{mode}.png --mode color,height,normal --normal-convention gl --smooth-height --underlayer render_pass.png
```
* `--mode`: One or more comma-separated modes. When multiple modes are passed, `{mode}` in `--out` is replaced (or `_{mode}` is appended before `.png`).
  * `color` (default): the lit render, including studio light, relief and reflections. Use it as the baked preview.
  * `transparent`: paint color with coverage alpha, for decals.
  * `albedo`: unlit paint color on the ground (sRGB, opaque). It ignores the studio light, relief, canvas tilt and any reference image.
  * `height` and `normal`: relief maps; see the options below.
  * `roughness`: perceptual roughness (0 to 1, linear grayscale). Paint shows its stored roughness, and bare ground reads `0.85`. Thin paint fades toward the ground using the same coverage weighting as the lighting.
  * `specular`: reflection strength times paint coverage (0 to 1, linear grayscale), so bare ground is `0`. The global `specular_sheen` gain is not applied.
  * `roughness` and `specular` include the neural gloss adjustment when the recording enables it, so they match the lit render.
* `--normal-convention`: `dx` (default, DirectX Y-down) or `gl` (OpenGL Y-up, for Godot/Blender/Unity URP).
* `--smooth-height`: Smooths the ~3.2 px deposit tooth grid in `height` and `normal` exports.
* `--bit-depth`: `8` (default) or `16`. A 16-bit PNG holds full-precision samples, which keeps smooth height and normal gradients from banding. Every mode supports it. Some importers quantize 16-bit PNG to 8 bits, so check the target engine. The same option is `bit_depth` in `render` requests and batch jobs; any other value is rejected.
* `--underlayer`: Optional PNG loaded onto `dry_substrate` before events run (overrides `underlayer_path` in JSON).

### Palette Export
```powershell
pigment-studio-ink.exe --export-palette palette.json
pigment-studio-ink.exe --export-palette palette.gpl
```

### Persistent Agent Daemon (`--serve`, JSON-RPC over stdin/stdout)
Keeps one Direct3D 12 `PaintGpu` instance and GPU checkpoints warm in memory for sub-50 ms iterative editing and inspection:
```powershell
pigment-studio-ink.exe --serve
```
Send one JSON object per line on `stdin` and read one JSON response per line on `stdout`:
* `{"op": "ping"}`
* See [Recovery and cancellable jobs](AGENT_TOOLS.md#recovery-and-cancellable-jobs) for set_autosave, autosave_now, list_recovery and run_job. The --serve error string is preserved alongside details.code and details.suggestion. A cancelled paint job retains the completed prefix in its recording.
* `{"op":"session_info"}` reports headless device, canvas, limits and timeline.
* `{"op":"estimate_film","additional_drawings":24}` forecasts retained bytes and drawing count.
* `{"op":"preflight_film","out":"preview.gif","count":3}` checks streaming. Omit count for regular film export. See [Production safeguards](PRODUCTION_ANIMATION.md#production-safeguards-in-074).
* `{"op":"open_project","path":"shot.pigment"}` (alias `load_project`) replaces the session painting with a native project and returns the `plates` summary. Save current work first. JSON recordings contain only the active recording.
* `{"op": "load_recording", "path": "strokes.json"}` (or `"recording": { ... }`)
* `{"op": "save_recording", "path": "strokes.json"}`
* `{"op": "apply", "events": [ ... ]}` (appends events incrementally and assigns missing stroke `id`s)
* `{"op": "move_stroke", "id": "s1", "dx": 40.0, "dy": -20.0}`
* `{"op": "edit_stroke", "id": "s1", "diameter": 64.0, "angle_deg": 45.0, "pressure_scale": 0.8}`
* `{"op": "delete_stroke", "id": "s1"}` / `{"op": "reorder_stroke", "id": "s1", "before_id": "s0"}`
* `{"op": "read_strokes"}` lists groups. Add `id`, `ids`, `group`, `indexes` or `inside` (an outline `[[x, y], …]` around most of their path) to describe strokes, and `"samples": true` for their paths.
* `{"op": "change_strokes", "changes": [{"do": "bend", "group": "tail", "at": [520, 310], "dy": -30, "reach": 90}]}` applies up to 64 `move`, `bend`, `path`, `edit` or `delete` changes, or none, and repaints once.
* `{"op": "undo_strokes"}` takes back the latest of the operations above that changed strokes, up to 16 in a row.
* `{"op": "add_plate", "name": "Fish"}` lays clear glass over the active plate, or over `above`, and paints on it from then on. `select_plate`, `change_plate` (`name`, `visible`, `offset`, `distance`, `above`), `delete_plate` and `restore_plate` work on the plates that `{"op": "plates"}` lists. All of them but `plates` accept `expected_revision`.
* `{"op": "add_drawing", "copy_of": "drawing-1"}` adds a drawing to the film of a glass plate and works on it from then on. `change_drawing` (`hold`, `offset`, `position`), `delete_drawing`, `select_frame` (`frame`, `plate`) and `change_film` (`fps`) work on the film, `add_in_betweens` (`from`, `to`, `count`, `ease`, `hold`) paints the drawings between two poses, `set_camera` (`keys` with `frame`, `x`, `y`, `zoom`, `shake`, `ease`) moves the camera, `render_film` (`out`, `repeat`, `max_edge`) writes it as GIF, MP4 or numbered PNG images, and `capture` takes a `frame`, `onion` and `camera`. See Frames in the [painting guide](PAINTING_GUIDE.md#frames).
* `{"op": "strokes_at", "x": 500.0, "y": 500.0, "radius": 24.0}`
* `{"op": "inspect_pixel", "x": 500, "y": 500}` / `{"op": "inspect_region", "x": 400, "y": 400, "w": 128, "h": 128}`
* `{"op": "brush_state", "brush": "round"}`
* `{"op": "capture", "out": "overview.png", "max_edge": 256}`
* `{"op": "capture", "out": "detail.png", "region": {"x": 150, "y": 90, "width": 120, "height": 96}}`
* `{"op": "capture", "surface": "palette", "out": "palette.png"}`
* `{"op": "inspect_palette", "x": 100, "y": 80}`
* `{"op": "render", "out": "out_{mode}.png", "mode": "color,normal", "normal_convention": "gl", "smooth_height": true, "bit_depth": 16}`
* `{"op": "set_lighting", "lighting": {"enabled": true, "impasto_depth": 1.0, "canvas_weave": 0.3, "specular_sheen": 0.6, "light_angle_deg": 135, "light_elevation_deg": 45, "neural_gloss": true}}` (studio light for captures and renders, or `null` for the flat view; paint and revision stay the same)
* `{"op": "set_canvas_size", "width": 3840, "height": 2160}` (resize canvas between `128×128` and `4096×4096`)

Unknown fields are rejected on every operation that takes parameters, on paint events and on stroke samples. The error names the field and, for paint events, its position in `events`.

`apply` checks every event before painting. If one is invalid, nothing is applied and the recording, paint, revision and batch undo history stay as they were.

New strokes sent through `apply` or `apply_batch` use the same brush contact model as the desktop. Studio sets the matching flag (`round_pressure`, `bristle_sweep`, `filbert_sweep`, `fan_sweep`, `knife_sweep` or `mop_sweep`) and saves it in the recording. Send the flag as `false` for the original footprint. Strokes marked `ink`, `charcoal`, `directional_mop`, `legacy_sweep` or `legacy_reservoir` are left as sent. `load_recording` and `--render` never add flags, so existing recordings replay unchanged. `auto_follow` still defaults to `false`.

Both operations return a `strokes` list in `--serve`:

```json
{"id": "s3", "bounds": [35, 15, 950, 50], "load_before_pct": 25.0, "load_after_pct": 15.44}
```

`bounds` is `[x, y, width, height]` clipped to the stroke's surface, or `null` if the stroke missed it. It is the extent of the path and brush size, not a measurement of changed pixels. Loads are percentages of a full brush. The difference is the net paint that left the brush, so pickup from wet paint and Auto Flow refills reduce it. One `set_mix` or dip adds 25%. Repeat it with `"clean": false` to load more. Ink and charcoal strokes report only `id` and `bounds`.

`warnings` appears when a stroke used an empty brush, ran out of paint or fell outside its surface. The stroke is still recorded. An empty Soft Mop or palette knife does not warn, because blending and scraping are normal uses. The live attachment applies the same defaults and field checks but does not return `strokes`. A retried batch returns its receipt without them.

### Undoable paint batches

On a fresh `--serve` process, `ping` reports revision 0 and an empty undo stack.

```json
{"op":"apply_batch","id":"pass-1","name":"Warm block-in","expected_revision":0,"events":[{"type":"set_mix","brush":"round","recipe":[0.4,0,0,0.5,0,0.1,0,0]},{"type":"stroke","surface":"canvas","brush":"round","diameter":38,"samples":[{"x":72,"y":64,"pressure":1}]}]}
{"op":"undo_batch","id":"pass-1","expected_revision":1}
```

Check `ping` for the current revision before each new batch. On success the response includes the ID, name, current revision, original commit revision, recording event count, undo depth, and status. Studio validates the entire batch before painting. An accepted batch adds one undo entry. Undo targets the latest retained batch and restores the GPU paint and brush state while truncating its recording events. Revisions advance after each commit or undo. The GPU retains up to 8, 4, or 2 undo steps depending on canvas size.

Retry with the same batch ID and original payload, including the original expected revision. The response reports `duplicate: true` and the batch's current receipt status, without applying the strokes again. Reusing an accepted ID with different content fails. Repeating an already completed undo also returns a duplicate receipt. Receipts are retained for the lifetime of the process, with a limit of 4,096 distinct accepted batch IDs.

Each batch can contain up to 64 events, 2,048 stroke samples, and 1,023 compiled paint commands. Supported events include oil strokes on the canvas or palette, brush service, pigment mixes, Auto Flow, clear and dry operations, and swatch changes. Stroke samples must stay within their surface and use nondecreasing timestamps. A single stroke can travel up to 8,192 px and use a diameter of 1–512 px.

Legacy mutation requests such as `apply`, `load_recording`, canvas resize, and stroke edits remain available. A legacy mutation request starts a new undo boundary and advances the revision. An `apply` that fails its checks does neither. Other legacy requests do both even if they fail. A failed `load_recording` keeps the current recording, paint and plates. Existing batch receipts remain available for retries. Native project export saves the live state without clearing batch undo history.

### Attach to an open workbench

Open the canvas you want to use and click **Attach agent** in its toolbar. Click **Copy live command** and pass that command to your external agent. The copied invocation uses the currently running executable and a token for this workbench's loopback connection. Treat the command as access to the canvas. Disconnecting revokes the connection.

The `live --session` client accepts newline-delimited `ping`, `apply_batch`, `capture`, `read_strokes`, `strokes_at`, `change_strokes`, `undo_strokes`, `plates`, `add_plate`, `select_plate`, `change_plate`, `delete_plate`, `restore_plate`, `add_drawing`, `change_drawing`, `delete_drawing`, `select_frame`, `change_film`, `set_camera`, `add_in_betweens` and `render_film` requests over stdin/stdout. A new attachment starts at revision 0. `ping` returns the canvas dimensions, tiling state, and writer. Passes use the same validation and command limits as the standalone batch API. The workbench displays the active pass, applies it over bounded frames, and acknowledges it after the GPU finishes. Keep the window drawable while the pass is running.

The agent holds the brush for the duration of the attachment. Pan and zoom remain available. **Pause** lets a started pass finish and rejects new or queued passes before they start. `ping` reports `paused: true`. After **Resume**, a rejected pass can be retried with the same ID and revision. **Cancel run** revokes the attachment after any started pass finishes, discards unstarted work, and returns the brush. Completed passes remain on the canvas. Use **Disconnect agent** for a normal handoff between passes. Each applied pass appears as one desktop undo step. The live attachment ends when Studio closes.

### Change strokes in an open workbench

The stroke operations work as in a standalone session. `"selected": true` names the strokes that the person selected with **Move stroke**, and works only here. They can select others while the agent is attached. Reading works while paused.

A change repaints over several frames, shows on the canvas in one step and is answered then. It is one desktop undo step and advances the revision, so pass `expected_revision` to avoid applying a retried request twice. `undo_strokes` works only while an agent's stroke change is the latest change to the painting. **Cancel run** and **Disconnect agent** stop an unfinished change, and the painting stays as it was.

### Live canvas capture

Send a capture request through the copied live command to inspect the attached canvas. It is available while paused. The PNG contains the rendered canvas, and the response gives the captured revision. Relative output paths resolve in the live CLI client's working directory.

```json
{"op":"capture","out":"overview.png","max_edge":384}
{"op":"capture","out":"ring-detail.png","region":{"x":300,"y":380,"width":240,"height":180}}
```

Omit `max_edge` for native resolution. Crops read back only the requested texture region. The attachment worker resizes and encodes the PNG off the workbench thread.

### Visual feedback

`capture` writes an sRGB PNG from the current display on the `canvas` (default) or the 512 × 256 mixing `palette`. Coordinates are local to the selected surface. Omit `region` for the whole surface. Add a positive `max_edge` to downsize with a box average while preserving aspect ratio to the nearest output pixel. Captures stay at native size if they already fit. Regions must be nonempty and entirely within the surface. The response includes the output path, source bounds, and final image dimensions. Crops read back only the requested region.

`inspect_palette` returns the displayed `srgb`, eight `wet_channels` masses in recipe order, and `wet_total` for a single palette-local point. Capture and inspection leave the painting and palette state unchanged.

### Ergonomic Agent Events (`v2` / `v3`)
* `dip_rack` accepts `"clean": true` to wipe the brush clean before dipping.
* `set_mix` loads a custom 8-channel recipe onto a brush in one event:
  ```json
  { "type": "set_mix", "brush": "round", "recipe": [0.5, 0.5, 0, 0, 0, 0, 0, 0], "clean": true }
  ```
* `stroke` events accept optional `"id"` and `"group"` string tags for non-destructive stroke tracking.

### Deterministic Batch Render (Animation / Overpaint)
Initializes Direct3D 12 and `PaintGpu` **once**, then renders every job deterministically (`Command::Initialize` + `equip_cabinet` between frames):
```powershell
pigment-studio-ink.exe --batch manifest.json
```

`manifest.json` format (`pigment-studio-batch-v1`):
```json
{
  "format": "pigment-studio-batch-v1",
  "shared_recording": "glaze_pass.json",
  "jobs": [
    { "underlayer": "frames/frame_0001.png", "out": "out/frame_0001.png", "mode": "color" },
    { "underlayer": "frames/frame_0002.png", "out": "out/frame_0002.png", "mode": "color" }
  ]
}
```
Each job may specify its own `"recording"`, or inherit `"shared_recording"`. Paths are resolved relative to the manifest file.

---

## Wet Brush Comparison

```powershell
target/release/pigment-studio-ink.exe --compare-brushes demos/brush-comparison/compare.json brush-results
```

The bundled board has a soft transition, a hard edge, and a curved stroke. It compares clean round and directional Soft Mop passes and a one-dip Filbert over the same wet paint. Each region exports one `<region>--before.png` control and one `<region>--after-<candidate>.png` per pass. Use a new output directory whose parent already exists.

For your own comparison, use the bundled manifest as a template. Its format is `pigment-studio-brush-comparison-v1`. The `base` field points to a recording relative to the manifest. Each `regions` entry contains `name`, `x`, `y`, `width`, and `height` in canvas pixels. Use names made of lowercase ASCII letters or digits with single hyphens between words, up to 48 characters. Each `candidates` entry contains a unique `name` and an `events` array of oil canvas strokes and optional `set_mix`, `service`, or `auto_flow` events. An empty event array produces a control copy.

Each pass replays the full base recording with the same canvas dimensions, lighting, and wet paint before adding its candidate events. Write candidate events using the v3 recording fields. Paths inside the base recording resolve relative to the base file. Cropping happens after painting, so paint outside the crop still participates in pickup and transfer. The command writes sRGB PNGs and leaves the input files intact. If an export fails partway through, earlier PNGs remain in the output directory.

## Texture sets for game engines

One command writes a complete PBR set for a target engine:

```powershell
pigment-studio-ink.exe --texture-set strokes.json --out textures --profile unreal --name oil_panel [--alpha] [--smooth-height]
```

In a `--serve` session the same export is `{"op": "texture_set", "out_dir": "textures", "profile": "unreal", "name": "oil_panel"}` and returns the manifest. `name` may contain letters, digits, `-` and `_`. Bad names and unknown profiles fail before anything is written.

The GPU renders master maps once, and the profile only reorders their channels. Every map is a 16-bit PNG; the preview is 8-bit.

| Profile | Normal Y | Packed material file | Layout |
| --- | --- | --- | --- |
| `unreal` | DirectX (Y down) | `_orm.png` | R occlusion, G roughness, B metallic |
| `godot` | OpenGL (Y up) | `_orm.png` | R occlusion, G roughness, B metallic |
| `threejs` (alias `gltf`) | OpenGL | `_orm.png` | R occlusion, G roughness, B metallic |
| `blender` | OpenGL | `_roughness.png` | Plain grayscale roughness |
| `unity-urp` (alias `unity`) | OpenGL | `_metallic_smoothness.png` | R metallic, A smoothness (1 − roughness) |
| `unity-hdrp` | OpenGL | `_mask.png` | R metallic, G occlusion, B detail mask, A smoothness |

Every set also contains `_albedo.png` (sRGB), `_normal.png`, `_height.png`, `_specular.png`, `_preview.png` (the baked lit render, valid for one light and tilt only) and `_manifest.json`. Paint has no metal and no baked occlusion, so metallic is 0 and occlusion is white.

* `--alpha`: the albedo becomes paint-only color with coverage alpha for decals, instead of opaque color over the ground.
* `--smooth-height`: smooths the deposit tooth grid in height and normal.
* The manifest lists each file with its channels and color space, the normal convention, how to decode height (`stored = (h + 0.15) / 1.15`, and one height unit is 3.5 pixels of rise, so the full range spans about 4 pixels), the material encoding, the mean specular over painted pixels for engines with only a scalar input, and short import notes for the profile. The recording's `lighting` block sets the preview, the impasto depth and neural gloss.
* Some importers reduce 16-bit PNG to 8 bits, and browsers always do. Check the import preview where precision matters.

## Lighting render state

The optional `lighting` block sets the studio light for color renders. Besides the light, it can carry `neural_gloss` (boolean) and `canvas_tilt_deg` (`[x, y]` degrees). Headless renders, `--serve` and batch jobs apply both and reset them for every recording, so one job never inherits another's state. When a field is absent it means conventional gloss and a flat canvas, which keeps older recordings pixel-identical. Recordings saved from the desktop write both fields explicitly, so a headless render matches what the workbench showed. The desktop starts with neural gloss on, so an agent that wants the same look must set `"neural_gloss": true` itself.

## Tube Indices (`load` / `dip` `tube: 0..7`)

| `tube` | Pigment | Code | Role |
| --- | --- | --- | --- |
| `0` | Hansa Yellow Light | PY74 / PY3 | Bright primary yellow |
| `1` | Phthalo Blue | PB15 | High-tinting transparent cyan-blue |
| `2` | Quinacridone Magenta | PR122 | Transparent cool violet-red |
| `3` | Titanium White | PW6 | High-hiding opaque white |
| `4` | Ultramarine Blue | PB29 | Semi-transparent warm blue |
| `5` | Burnt Sienna | PBr7 | Warm transparent earth brown |
| `6` | Cadmium Red / Vermilion | PR108 / PR106 | Opaque warm scarlet red |
| `7` | Bone Black / Sepia | PBk9 | Deep neutral black |

---

## Atelier Rack Slots (`dip_rack` `slot: 0..19`)

The workbench shows Studio Essentials (slots 0–7). Slots 8–19 are reserved for existing recordings and future calibration.

| `slot` | Name | Code | Opacity |
| --- | --- | --- | --- |
| `0` | Titanium White | PW6 | Opaque (High hiding) |
| `1` | Hansa Yellow Light | PY3 | Semi-transparent |
| `2` | Cadmium Red Medium | PR108 | Opaque (High covering) |
| `3` | Quinacridone Magenta | PR122 | Transparent (Glaze) |
| `4` | Phthalo Blue | PB15 | Transparent (High staining) |
| `5` | Ultramarine Blue | PB29 | Semi-transparent |
| `6` | Burnt Sienna | PBr7 | Semi-transparent |
| `7` | Bone Black | PBk9 | Semi-transparent |
| `8` | Genuine Sepia (Squid Ink) | Natural Marine Melanin | Semi-transparent (Marine glaze) |
| `9` | Genuine Vermilion (Cinnabar) | PR106 | Opaque (Heavy mineral) |
| `10` | French Yellow Ochre | PY43 | Semi-opaque |
| `11` | Cyprus Raw Umber | PBr7 | Semi-transparent |
| `12` | Rose Madder Genuine | NR9 | Transparent (Gem-like glaze) |
| `13` | Italian Terra Verte (Green Earth) | PG23 | Transparent (Delicate glaze) |
| `14` | Lapis Lazuli (Fra Angelico Blue) | Natural Lazurite | Semi-transparent (Crystalline) |
| `15` | 24K Shell Gold in Oil | Genuine Gold Leaf (Au) | Opaque (Metallic reflectance) |
| `16` | Tyrian Imperial Purple | Natural Murex | Transparent (Royal crimson glaze) |
| `17` | Cobalt Violet Deep | PV14 | Semi-transparent (Crystalline) |
| `18` | Mummy Brown (Caput Mortuum) | Pitch & Asphaltum | Transparent (Rich asphaltum glaze) |
| `19` | Dragon's Blood Resin | Natural Dracaena | Transparent (Amber crimson glaze) |

---

## Brush Profiles (`BrushKind`)

| `brush` | Directional | Behavior |
| --- | --- | --- |
| `round` | No | Classic soft-edge round oil brush |
| `flat` | Yes | Hog-bristle flat with deep persistent furrows & dry-brush skip |
| `filbert` | Yes | Almond/oval tip with soft tapered corners & bristle grooves |
| `fan` | Yes | Curved arc of 9 separated bristle tufts |
| `palette_knife` | Yes | Sharp steel blade; thick opaque impasto when loaded, 4x scrape/smear when unloaded |
| `soft_mop` | No | Feathered radial blender with high pickup for softening wet edges |

Set `"ink": true` on a `stroke` for fluid dripping ink, or `"charcoal": true` (`"erase": true` to erase) to draw on the Sketch layer.

### Continuous palette knife strokes

Set `"auto_follow": true` on a knife stroke to steer the blade across the path. The first moving pass starts perpendicular to travel. A stationary tap uses the stroke's `angle_deg`.

Set `"knife_sweep": true` to integrate the blade's contact between samples. Pickup and deposit follow the distance traveled. New desktop knife strokes record this flag for both manual and automatic steering. Existing recordings default to their original dab behavior.

For a deliberate turn, set `angle_deg` on individual samples. A sample angle overrides auto-follow at that point and the blade interpolates along the shortest rotation between samples. The angle describes the blade's long edge, with 0° horizontal and 90° vertical. Reduce `pressure` toward the end to taper the mark.

```json
{
  "type": "stroke",
  "surface": "canvas",
  "brush": "palette_knife",
  "knife_sweep": true,
  "diameter": 64,
  "samples": [
    { "x": 300, "y": 500, "pressure": 0.85, "angle_deg": 90 },
    { "x": 440, "y": 540, "pressure": 0.70, "angle_deg": 115 },
    { "x": 520, "y": 610, "pressure": 0.10, "angle_deg": 140 }
  ]
}
```

Use one stroke for the full sweep so the blade carries wet pigment forward across sample points.

### Split-loading the hog-bristle flat

With **Flat** selected, choose **Left**, **Middle**, or **Right** before dipping into a pigment or custom jar. The meters show the current amount and color in each lane. The lanes rotate with the brush. **Clean** clears one lane and **All** makes subsequent dips load the full brush. Studio disables the shared Auto Flow mix when you dip or clean a single lane to preserve the split load.

Use `{"type":"service","brush":"flat","action":{"kind":"clean_lane","lane":"left"}}` to record a single-lane clean.

In a recording, give a flat brush's `dip_rack` or `dip_custom` action an optional `lane`. For example, this loads Hansa Yellow Light onto the left edge:

```json
{"type":"service","brush":"flat","action":{"kind":"dip_rack","slot":1,"lane":"left"}}
```

For a three-color stroke, dip the opposite edge in Phthalo Blue (slot 4) and dip the middle in both jars. Use `"bristle_sweep": true` on the flat stroke. Broad pressure brings the bundles into contact and lighter pressure leaves broken bristle marks. Use Auto-follow or per-sample angles to turn the brush. New desktop flat strokes record the swept contact flag. Older recordings use their original footprint.

### Round brush pressure

Set `"round_pressure": true` on a Round stroke to use the desktop brush's refined pressure curve. Light pressure gives a smaller contact area and deposits less paint. A firm pass opens the tip, and easing pressure while moving tapers the mark. The `diameter` field still sets the brush size at full pressure. Include the last few positive-pressure samples before lifting to describe the taper.

### Filbert rolls and tapers

Set `"filbert_sweep": true` on a Filbert stroke to use the desktop brush's swept oval contact. Start with the long axis across the path for a broad mark. Turn the long axis toward the path with per-sample `angle_deg` to present the narrow edge, then ease `pressure` as you lift. Auto-follow holds the broad orientation through curves. The three paint lanes carry color through the turn.

### Fan brush tufts

Set `"fan_sweep": true` on a Fan stroke to use the desktop brush's nine spreading tufts. A light pass leaves separate streaks. Firm pressure splays the tufts into a continuous mark, and easing pressure separates them again near the lift. Use Auto-follow or per-sample angles to turn the fan through a curve.

### Soft Mop sweep

Set `"mop_sweep": true` on a Soft Mop stroke to use the continuous swept radial capsule (`v3`).

For the directional prototype, set `"directional_mop": true` on a `"brush": "soft_mop"` stroke. This enables sweeping and aligns the long axis with each segment of the recorded path. The oval retains the round Mop's length along the path and uses 48% of its width across the path at the same diameter and pressure. A stationary mark uses the stroke's `angle_deg` with the long axis perpendicular to that angle. The prototype shares the Soft Mop reservoir and transfer settings. The bundled wet board includes matching round and directional passes. Desktop strokes continue to use the round footprint.

### Wet paint transfer

Oil stroke events can include `"transfer": {"pickup": 1.4, "laydown": 0.55}` in recording replay. Both values are multipliers from 0 to 2 and individually default to 1. Pickup scales how much wet paint leaves the surface and enters the brush. Laydown scales how quickly the brush puts paint back and how much it can deposit per contact area. A zero value disables that direction of transfer. Pickup has an upper bound below complete removal at each contact. A high-pickup, low-laydown pass can retain color in the brush for a later stroke. Brush geometry and the desktop brush controls use their existing settings.

Run `--compare-brushes demos/brush-comparison/compare-transfer.json transfer-results` to compare a clean seam-softening pass and a preloaded color-carry pass. The manifest holds pressure, stroke path, and brush geometry fixed for each comparison row.

### Splatter & Gravity (`v3`)

* `splatter`: Velocity- and whip-driven ballistic paint splatter (`brush`, `settings`: `{ viscosity, sling_throw, droplet_size, spray_density }`, optional `tile`, `samples`).
* `gravity_step`: Coalesced GPU gravity simulation steps (`strength`, `viscosity`, `angle_deg`, `steps`).

## Auto Flow
Each oil brush remembers the last deliberately dipped supply independently. Enable or disable it through an event in a recording or the serve API apply command.

~~~json
{"type":"auto_flow","brush":"filbert","enabled":true}
~~~

Dip into a rack/custom jar, or use set_mix, to select the supply. Enabling Auto Flow primes available space and replenishes paint lost during oil transfer. Wet paint picked up from the canvas remains in the bristles. Disabling it retains the current load. No selected supply means no refill. A service wipe clears paint; reapplying auto_flow with enabled=true primes the saved supply immediately. The brush_state query reports the combined load, auto_flow and feed_recipe for each brush. Auto Flow state and supply recipes are preserved in new project files and GPU undo snapshots. Earlier project files open with Auto Flow off.

## Explicit paint materials

Agent `set_mix` and `service` loading/dipping events accept an optional `material`. Use a preset (`matte`, `eggshell`, `satin`, `semi_gloss`, `gloss`, `high_gloss`) or numeric `reflection_strength` and `roughness`, each finite and between 0 and 1. `sheen` is an alias for `material`; supplying both is an error. Unknown event/action fields and invalid materials are rejected.

```json
{"type":"set_mix","brush":"round","recipe":[0,0,0,0,0,0,0,1],"material":"high_gloss","clean":true}
```

```json
{"type":"service","brush":"flat","action":{"kind":"dip_rack","slot":7,"lane":"left"},"material":{"reflection_strength":0.12,"roughness":0.78}}
```

A material applies only to the incoming paint. It does not recolor the pigment, repaint a source jar, or overwrite the material of paint already in the brush. With `clean:false`, `set_mix` adds its usual quarter-load dose and mass-mixes both pigment and material. Dip, load, Flat-lane capacity, wiping, and cleaning retain their existing rules. Auto Flow remembers the resolved incoming material with its supply recipe. Custom-jar dips can override incoming material in the same way. Cleaning and wiping reject a material override.

Presets are estimates shared with the catalog. Parsing resolves them immediately; saved recordings contain numeric material objects. Replays therefore preserve an explicitly selected finish even if preset values later change. Desktop rack dips also record their resolved material values. Omitting material retains the existing source/default behavior; headless sessions do not implicitly load desktop sheen preferences.

`capabilities --json` advertises the supported material values and examples. The Codex `paint_pass` adapter accepts optional `material` and `clean` fields for each stroke and forwards them to `set_mix`.

### Sheen inspection

- `inspect_pixel` reports `wet_material`, `dry_material`, and `surface_material`. The surface value is the visible finish composed from the wet topcoat and dry ground, used as input to lighting, before neural adjustments and reflections.
- `brush_state` reports the load and material in each lane. Directional brushes list left, middle, and right. `feed_material` describes the saved Auto Flow supply even while Auto Flow is off.
- `{"op":"inspect_custom_jars"}` lists each zero-based custom jar slot, its paint mass, and its current material.

Each material has numeric `reflection_strength` and `roughness`. Empty samples return `null`. These queries leave the session revision and paint state intact.

### Compare reflections across canvas tilt angles

In a headless agent session, send:

```json
{"op":"tilt_sweep","out_dir":"tilt-views","angles_deg":[[-45,0],[0,0],[45,0]],"max_edge":512}
```

Supply 1 to 16 angle pairs in yaw, pitch order, each between -45 and 45 degrees. The optional `region` uses canvas pixel coordinates with `x`, `y`, `width`, and `height`. Each angle produces an indexed lit PNG and a reflection-only PNG. The images use canvas coordinates and the requested angle changes the lighting and reflections while keeping the image aligned across views.

The response includes the source bounds, revision, angle, PNG paths, and mean and peak reflection sRGB luma (0–255). Measurements use the original region before PNG resizing and include every pixel in that region. Crop to the same painted area for a direct comparison. The sweep enables lighting for the captures and uses the session's other lighting settings. It restores the session view and leaves paint, revision, and undo history intact. Use a fresh output directory to keep prior sweeps.

The standalone Codex painting adapter exposes this as `compare_canvas_reflections`. The live desktop attachment continues to support regular canvas capture.

### Metallic brush dips

Use a service event such as `{"type":"service","brush":"round","action":{"kind":"dip_metal","metal":"gold"}}`. The metal can be `gold`, `silver`, `pearl_gold`, `interference_violet` or `peacock_teal`. The last three are transparent mica that needs studio light and shows best over dry black. A Flat brush also accepts `"lane":"left"`, `"middle"` or `"right"` inside the action. These are additive dips and use the same capacity and Auto Flow behavior as other brush loads.
