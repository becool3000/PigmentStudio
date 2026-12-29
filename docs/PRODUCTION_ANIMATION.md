# Production animation

## Portfolio playback in 0.7.5

Study The Last Match for continuity across cuts, First Flight for a repeating movement against a held background and Last Train Home I for a painting built up over time. These previews have no editable plates. Use a saved .pigment project for production edits. See [Sprite loops](GAME_ASSET_PRODUCTION.md#sprite-loops-in-075) for frame stepping and sheet import.

For cyclic motion sample frame i at phase i / frame_count. Leave out the repeated end pose. Step across the wrap, check planted points and delay trailing shapes such as a scarf or flame. Reserve repeated poses for deliberate holds. Review at playback speed before adding more frames.

The [animation, resume and recover lessons](QUICKSTART.md) demonstrate two key drawings, reopening a native project and resuming a numbered PNG export.

## Production safeguards in 0.7.4

Use these operations with `--serve`. Check `capabilities --json` on older installations. Read the response under `data` after checking `ok`.

### Inspect the session and budget

```json
{"op":"session_info"}
{"op":"estimate_film","additional_drawings":24}
```

Session info reports the Studio version, GPU and backend, canvas, active plate, drawing when applicable, frame, fps, event count, revision, journal state, autosave status, available operations, film formats and limits. Save your own .pigment checkpoint before a large pass.

`drawing_memory` tracks the 3 GiB retained drawing budget. It includes used, remaining and maximum bytes, the glass drawing count and the 600 drawing limit. Shared buffers count once. The working canvas, undo buffers and other GPU allocations are outside this counter.

Count **new drawings**, excluding existing keys, holds and repeated frames. The forecast adds one full wet canvas and two independent palettes per new drawing. Compare `estimated_bytes` with `drawing_memory.limit_bytes` and read `likely_to_fit` and `projected_warning_percent`. Small marks and shared copies can cost less. Extra dried layers can cost more. Recheck after the first few poses. A forecast reserves no memory.

Plate and drawing operations, `plates`, `session_info` and preflight include warnings at the highest current threshold. Look at `drawing_memory.warning_percent` (null below 70).

| Used | Agent action |
| --- | --- |
| 70% | Forecast the rest of the shot before adding poses. |
| 85% | Reuse drawings with holds or cycles. Consider streaming when one plate moves. |
| 95% | Save to a fresh .pigment path now. Check the budget before continuing. |

### Check an export

For a proposed timeline, use format (gif, mp4 or png), frames and fps. The check leaves the timeline unchanged. When timing differs, the reply sets `planning_only` and `ready:false`. A format-only check uses the temporary drive. Always repeat with the actual output path.

```json
{"op":"preflight_film","format":"mp4","frames":240,"fps":24}
```

For an existing film, copy the intended export request and change only the operation. Choose one of these examples.

```json
{"op":"preflight_film","out":"review.mp4","repeat":2,"max_edge":720}
{"op":"preflight_film","out":"creek.gif","count":9,"looped":true,"ease":"both","max_edge":720}
{"op":"preflight_film","out":"frames","count":9,"looped":true,"start_frame":11}
```

- Without `count`, check `render_film`. With `count`, check `stream_film` and the space for one temporary pose. Select an animated glass plate with at least two compatible keys. Other plates must be static and the camera must have no keys. Use the current fps and omit repeat and frames.
- A successful request can report `ready:false`. Read `errors`, correct the issue, and check again. Review `warnings` even when ready, including camera overscan, visible board under transparent PNGs and disk pressure. Invalid JSON or field types can fail at the request level.
- Inspect `export` for dimensions, fps, timeline frames, output frames with repeats, frames remaining, available disk bytes and uncompressed RGBA size. Encoded output and temporary files vary. The probe uses a disposable directory at the nearest existing parent and initializes the Windows H.264 writer for MP4. It leaves the requested output untouched. A successful probe cannot guarantee future writes.
- PNG resume checks decode earlier frames, check dimensions and refuse later conflicts. Use identical artwork and settings. No comparison with the current painting is made.
- Preflight never renders the film. For a ready check with the actual path, replace the operation with `render_film` or `stream_film`, removing planning fields `format`, `frames` and `fps`. Recheck after edits or destination changes.

## Resume an editable film

For 0.7.4 headless sessions see [Recovery and cancellable jobs](AGENT_TOOLS.md#recovery-and-cancellable-jobs). Enable opt-in native snapshots before long passes. Check session_info for errors and save explicitly before starting a job.

```json
{"op":"set_autosave","enabled":true,"directory":"recovery","interval_seconds":120,"keep":3}
{"op":"autosave_now"}
{"op":"list_recovery","directory":"recovery"}
```

Use run_job with a new directory and nested request to monitor apply, bulk_apply, load_recording, render_film or stream_film. Read progress.json externally and create cancel in that directory to stop. A cancelled paint pass keeps completed events. Check details.code before retrying.

After a successful preflight use a separate job folder for progress. For an existing film use the following request.

```json
{"op":"run_job","directory":"jobs/review-01","request":{"op":"render_film","out":"review.mp4","max_edge":720}}
```

Save a native project before closing Studio. In a later `--serve` session, open that file to continue with the glass plates, drawings, wet paint, holds, camera and frame rate. Save a new version after editing.

```json
{"op":"render","out":"shot-01.pigment"}
```

In the new session use the plate and drawing IDs in the reply. The example assumes the first glass plate.

```json
{"op":"open_project","path":"shot-01.pigment"}
{"op":"select_frame","plate":"plate-1","frame":1}
{"op":"plates"}
{"op":"render","out":"shot-02.pigment"}
```

Check `plates.drawing_memory` before expanding a shot. The fields `used_bytes`, `remaining_bytes` and `limit_bytes` track the retained drawing budget with shared buffers counted once. Space varies with the painted area and shared copies. Check again after edits. Use holds, cycles or streamed interpolation to reduce retained drawings. Plate and drawing offsets are signed whole pixels `[x, y]`. Round absolute positions once per frame to avoid accumulating drift.

See [Procedural painting](PROCEDURAL_PAINTING.md) for seven seeded oil tools, save_recipe, load_recipe and reusable layered paint_recipe events. Use `guide PROCEDURAL_PAINTING.md` from Studio.

Use [Batch production](BATCH_PRODUCTION.md) for self-contained frame recordings. Keep shared wet state, cameras and glass plates in render_film. Check the ordered output with inspect_flicker.

Lock the scene dimensions, palette, light, thresholds and seed. Generate jitter, angle and size for the full scene grid before cropping. Subtract each crop origin from scene points and discard outside points last. Restarting a random sequence inside each crop changes which marks land on stationary features.

Paint eight consecutive drawings including a moving crop. Compare adjacent renders in scene coordinates over stationary regions only. Record mean absolute channel change and inspect the worst pair. In one reported courtyard shot this fell from 7.7 to 1.1–1.6 on an eight-bit scale. Measure scale changes separately. A fixed grid can still slide across moving forms.

Use full-resolution guides, named stroke groups and pose-specific contact shadows. Cache identical poses only when light, palette, scale and all paint inputs match. Try holding each drawing for three frames at 24 fps. Preview playback before committing a batch. Keep editable originals for revisions.

## Studio checks

Use inspect_difference between registered PNG frames with include limited to stationary areas. Inspect changed regions visually. Deliberate motion belongs outside the mask. See [Agent tools](AGENT_TOOLS.md) for requests and limits.

## Target planning

Call plan_scene with representative full-frame poses. Reuse the returned scene in plan_target with the true origin of each crop. Hold scale, spacing, material and thresholds constant. Run inspect_flicker over eight aligned renders before committing a batch. Keep the masks and scene object with the production script.

## Poses and lighting

Use change_mix on a copied pose for an eased pigment transition with add_in_betweens. Keep the order of brush loads and stroke IDs intact. Board ink is a fixed foreground overlay. Use dark oil for lines that move on the glass. Test metallic strokes on their plate under two light angles.

For delivery use render_film with light_keys and optionally transparent true for PNG frames. Test transparency on the intended background. Save the .pigment project and the export request. See [animation tools](AGENT_TOOLS.md#animation-production-tools) for exact parameters.

## Streaming between keys in 0.7.3

Use headless `stream_film` when only one glass plate moves. Keep the board and other plates static, with no camera keys. Select the animated plate. Make at least two poses by copying a drawing and changing its strokes, pigment loads or offset. Use a hold for stillness. Save a .pigment copy of your keys first.

```json
{"op":"stream_film","out":"creek.gif","count":9,"ease":"both","looped":true,"max_edge":720}
{"op":"stream_film","out":"frames","count":9,"ease":"both","looped":true,"transparent":true}
```

Choose a new .gif, .mp4 or PNG directory. The current frame rate and pose holds are preserved. Count adds 1 to 60 temporary drawings per gap. Looped adds the closing transition without duplicating the first key. Two single-frame keys with count 9 and looped true produce 20 frames. Use up to 3,600 frames. Light keys use the final frame numbers. Transparent output requires PNGs and a hidden board. The canvas and key poses still need to fit in memory. Only one generated drawing is retained at a time and two PNG encoders can work in parallel.

For an interrupted PNG sequence, inspect the last contiguous set of completed frames. Reissue the identical request with `start_frame` set to the first missing frame, counted from 1. Studio decodes earlier PNGs and checks dimensions. It refuses to overwrite later files. Move any later frames aside first. Use a fresh directory when the artwork, timing or settings have changed. Resume does not compare the content of earlier images to the current keys. A failed GIF or MP4 export must restart from the beginning.

For editable in-betweens use add_in_betweens. Use render_film for cameras or multiple animated plates. Independent recording sequences can still use [Batch production](BATCH_PRODUCTION.md).
