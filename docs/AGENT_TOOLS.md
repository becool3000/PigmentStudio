# Agent tools for looking, painting and remembering

## Session safety in 0.7.5

Use capabilities and session_info on Windows. Before a full clear or dry, render to an unused .pigment path and save the recording. Wait for each reply. Check the brush after a pickup or wipe and inspect wet and dry pigment at the intended point before sampling. A displayed linen color alone cannot fill a jar.

```jsonl
{"op":"session_info"}
{"op":"brush_state","brush":"round"}
{"op":"inspect_pixel","x":64,"y":64}
{"op":"render","out":"before-dry.pigment"}
```

Interactive undo can retain fewer steps after broad operations. The browser targets 256 MiB (64 MiB on a 512 px canvas) and Windows interactive painting targets 768 MiB for retained GPU undo payloads. Both preserve the latest step even if it exceeds the target. These budgets are separate from film drawing memory and headless journal checkpoints. If history is insufficient, open the saved project in a fresh session.

The browser prototype has no public agent transport. For local development checks, await `window.pigment.painter.pixels(false)` for the canvas or `pixels(true)` for the palette. This submits queued paint. Finish the stroke before checking a tap. A pending sample must resolve positively at the same point and surface before fill_jar can commit once. Avoid interleaving inspection and jar gestures.

Start with [seven runnable lessons](QUICKSTART.md) for Claude Code, Codex and Gemini. Discover the built-in recipes and inspect one before using paint_recipe.

```jsonl
{"op":"list_recipes"}
{"op":"get_recipe","id":"short_fur"}
```

Before a film pass in `--serve`, check [Production safeguards](PRODUCTION_ANIMATION.md#production-safeguards-in-074).

```json
{"op":"session_info"}
{"op":"estimate_film","additional_drawings":24}
{"op":"preflight_film","out":"review.mp4","max_edge":720}
```

Read current limits and drawing memory. Forecast additional editable poses, excluding holds. At 70% recheck capacity, at 85% consider streaming, and at 95% save the project. For streaming preflight include the same count and loop settings as stream_film. Check data.ready, errors and warnings before issuing the real export. Estimates depend on painted area, palette sharing and dried layers.

For native films use `{"op":"open_project","path":"shot.pigment"}` in a new `--serve` session. See [Resume an editable film](PRODUCTION_ANIMATION.md#resume-an-editable-film) for drawing memory and whole-pixel offsets.

For headless stream_film with one animated plate see [Streaming between keys](PRODUCTION_ANIMATION.md#streaming-between-keys-in-073).

See [Procedural painting](PROCEDURAL_PAINTING.md) for seven seeded oil tools, save_recipe, load_recipe and reusable layered paint_recipe events. Use `guide PROCEDURAL_PAINTING.md` from Studio.

See [Batch production](BATCH_PRODUCTION.md) for bulk_apply, its profile, and --production with status, pause and resume. These tools are for headless work.

For observation see [subject studies](SUBJECT_STUDIES.md). Study a subject at both silhouette and detail scale.

Run `capabilities --json` first. These examples are individual JSON lines for `--serve`. In an attached workbench use display captures and the same new marks inside `apply_batch` with the current revision and a unique batch ID. Use absolute capture paths there. Keep analysis, file references, studies, palette queries and named workspaces in a headless session. The desktop View menu also offers Studio Inspection. Refresh its snapshot after painting.

## Inspect before touching paint

```json
{"op":"capture","view":"grayscale","out":"values.png","max_edge":320}
{"op":"capture","view":"notan","threshold":0.46,"out":"masses.png","max_edge":320}
{"op":"inspect_view","region":{"x":10,"y":12,"width":90,"height":80},"sample":[48,30]}
{"op":"inspect_view","path":"source.png","sample":[64,60],"grid":3,"out":"grid.png"}
{"op":"inspect_view","path":"source.png","overlay":0.4,"out":"overlay.png"}
{"op":"compare_sheet","paths":["values.png","masses.png"],"max_edge":320,"out":"studies.png"}
```

Display views include color, grayscale, notan, blurred, mirrored, edges, saturation and temperature. Inspect the thumbnail for large groups, then check a crop. Notan thresholds encoded luma from 0 to 1. Edge brightness amplifies local luma differences. Saturation uses HSV saturation and temperature compares red and blue. These are visual aids. The headless capture views wetness and thickness show the active drawing's wet mass compressed as mass / (1 + mass) and the engine height export. They ignore the camera and other plates, so use them without frame, camera or onion options.

For `inspect_view`, omit path to inspect the displayed canvas. Supply a local PNG to inspect a reference or earlier capture, without importing it into the painting. Sample coordinates are absolute source pixels even with a crop. An overlay places the source at the specified opacity over the current canvas, stretched to the source bounds. Use matching framing for meaningful RGB differences. Grid divisions run from 2 to 64. Analysis uses the source before filtering, compositing and resizing.

Read the 16-bin luma histogram, shadow/mid/light counts, dominant 32-level RGB bin centers, saturation, warm pixel fraction and local contrast. Grid summaries run left to right across three rows. Low edge density and low contrast can identify quiet areas. The edge-weighted center estimates where detail clusters. Confirm your interpretation by eye. Use inspect_pixel for actual wet and dry pigments, inspect_region for coverage and height and brush_state for paint remaining on a brush. A sheet fits up to 16 local PNGs to the first image's aspect ratio. max_edge limits each cell.

## Animation production tools

Use headless --serve for scene planning, measurement and color edits. The film export options also work on a live attachment with an absolute output path.

```json
{"op":"plan_scene","paths":["pose01.png","pose04.png","pose08.png"],"palette_size":16,"seed":17}
{"op":"plan_target","target":"crop.png","scene":{"width":1080,"height":1920,"seed":17,"palette":[[1,0,0,0,0,0,0,0],[0,0,0,0,1,0,0,0]]},"origin":[80,160],"material":"figure","spacing":10,"stage":"block"}
{"op":"inspect_flicker","paths":["frame-0001.png","frame-0002.png","frame-0003.png"],"include":"still.png","threshold":8,"out":"changes.png"}
{"op":"change_mix","index":0,"recipe":[0,0,0,1,2,0,0,0]}
{"op":"render_film","out":"transparent-frames","transparent":true,"max_edge":720}
{"op":"render_film","out":"light-sweep","light_keys":[{"frame":1,"angle":295,"elevation":40,"tilt":[-12,0]},{"frame":8,"angle":335,"elevation":50,"tilt":[12,0]}]}
```

**Lock a scene.** Give plan_scene 1–64 representative full-size PNGs of identical dimensions. It samples their opaque colors to build up to 48 pigment recipes. Save the returned scene object with your script. Supply it verbatim to plan_target instead of separate palette, palette_size and seed fields. The two-color scene above illustrates the shape. Replace its palette with approved recipes for a restricted palette. The target PNG must fit the current drawing canvas exactly. Origin is the crop's top-left pixel in the larger scene, default [0,0]. Use the same scale, material, stage, spacing and thresholds across poses. Grid centers and random turns stay in scene coordinates. The target still determines stroke paths and crop boundaries can shorten them. Keep a margin when painting cutouts.

**Test eight drawings.** Feed inspect_flicker 2–256 equal-sized registered PNGs in playback order. Use white in include for static areas and white in protect for exclusions. Avoid intentional camera motion or light changes during this check. Each adjacent pair reports one-based from and to positions, mean absolute premultiplied RGB change, mean alpha change and how many pixels exceeded threshold in any channel. Values use a 0–255 scale. Threshold defaults to 8 and only affects the count and optional peak-change heatmap. Worst pair uses the larger of its two means. Recheck the worst pair by eye. This measures change in the selected region without estimating motion.

**Animate pigment.** Copy a drawing, then use change_mix on the zero-based set_mix event index in the copy. Check the sequence in save_recording first. It normalizes eight pigment weights and replays subsequent paint, so other strokes sharing the load can change too. Use expected_revision for concurrent work and undo_strokes to reverse the change. Run add_in_betweens on the two drawings. Matching clean and reservoir flags, brush, event slots and corresponding stroke identities allow eased interpolation of pigment parts. Keep the stroke lists aligned. Unmatched drawings retain the nearer pose's colors.

**Render.** Light keys use increasing one-based frames. Angle runs clockwise from the top through 360 degrees, elevation is 0–90 degrees and tilt is [yaw,pitch] within ±60 degrees, default flat. Keys enable light for the export. The shortest azimuth arc, elevation and tilt interpolate linearly, with endpoints held. Tilt changes reflections and lighting. Camera keys control framing. For a still painting, the last light key sets the duration up to 3,600 frames. For an existing film, keys must fit its duration. Keep these settings in the export request for reuse.

Use transparent true with a new PNG folder. It preserves paint opacity including soft edges and resizes using alpha-weighted color. Hide opaque painted backgrounds first. Omit max_edge for full resolution. GIF and MP4 use the normal background. Check a frame over both light and dark colors with inspect_composite.

## Production inspection and selective repair

Use these six operations in headless --serve. They leave the painting untouched. Omit path to read the displayed canvas, or pass a local PNG as path. For canvas difference, tile and scale checks, mode accepts color (default), albedo or transparent. Match the target rendering mode and framing. Coverage and compositing automatically read transparent paint on the canvas. Use separate output filenames to preserve sources.

```json
{"op":"inspect_difference","target":"study.png","mode":"albedo","threshold":34,"include":"subject.png","protect":"approved.png","out":"heat.png","mask":"fix.png"}
{"op":"inspect_coverage","min_alpha":225,"include":"subject.png","mask":"thin.png","out":"gaps.png"}
{"op":"plan_corrections","mask":"thin.png","diameter":3,"spacing":1,"recipe":[0,0,0,1,0,0,0,0]}
{"op":"inspect_tile","path":"ground.png","out":"repeat.png"}
{"op":"inspect_scale","width":320,"height":180,"out":"delivery.png"}
{"op":"inspect_composite","path":"tree.png","width":60,"height":80,"background":"terrain.png","x":20,"y":12,"out":"scene.png"}
```

**Find faults.** Difference flags the largest absolute RGB channel error strictly above threshold (default 34 of 255). Alpha is checked separately by coverage, which flags values below min_alpha (default 225). A flattened opaque PNG cannot reveal bare paint. Both operations accept optional include and protect PNGs. All inputs must match pixel dimensions. White selects, black excludes (each RGBA channel at least 128 counts as white). Protection wins. Skip the subject mask only if the entire canvas should be covered.

Read checked_pixels, flagged_pixels and region_count. The largest 64 four-connected regions include x, y, width, height, pixels and peak error or alpha shortfall. Coordinates start at the top left. Optional out shows yellow through red for increasing errors. Optional mask writes every flagged pixel in white. Check intentional broken paint by eye.

**Plan repairs.** Use a canvas-sized mask for one local color at a time. Choose a matching eight-part pigment recipe. The white example above only suits a white ground. Diameter is 1–256 pixels. Horizontal scan spacing defaults to half the diameter rounded down, at least one. Use spacing 1 for isolated specks. Up to 128 gestures return in events. Pass next as start with identical settings for another page until next is null. Review a small subset with plan_marks, checkpoint, then submit the original selected gestures through apply. Observe expanded limits for apply_batch. Reinspect before continuing. Each planned correction includes a hard oil clip. Use region_define for additional protection and avoid repainting unrelated colors.

**Check delivery.** Tile compares the average largest RGBA channel step across each seam with the largest interior row or column average. Review flags a larger seam. Inspect the optional 2 by 2 sheet visually too. Omit out for large tiles whose sheet would exceed 8192 per side or 16 megapixels. Scale and composite require a PNG out and exact nonzero width and height no larger than the source. Preserve aspect ratio yourself. Composite places the resized foreground inside the background at x,y (centered when omitted). Check the actual game camera separately.

## Painting from a study

These headless requests return plans. The canvas changes only when you submit events. Use your own study or a permitted target, aligned to the current canvas. All PNG inputs must match the canvas exactly. Turn tiling off before using clips.

```json
{"op":"material_presets"}
{"op":"plan_target","target":"study.png","stage":"block","material":"sky","palette_size":12,"seed":17,"limit":16}
{"op":"plan_target","target":"study.png","stage":"model","material":"water","include":"creek.png","protect":"approved.png","threshold":26,"min_alpha":200,"seed":17}
{"op":"plan_target","target":"study.png","stage":"detail","material":"figure","direction_map":"flow.png","turn_deg":3,"spacing":3,"diameter":5,"limit":12}
{"op":"plan_clip","polygon":[[10,10],[100,10],[64,80]],"protect":"eyes.png"}
{"op":"plan_clip","mask":"silhouette.png"}
{"op":"plan_marks","events":[{"type":"gesture","kind":"sweep","path":[[12,30],[88,48]],"clip":[[20,20,40,40]],"recipe":[0,0,0,0,4,1,0,0],"diameter":24}]}
```

**Choose paint.** Query material_presets for oil (default), figure, sky, water, grass, snow and stone. Each describes the brush, block diameter, length in diameters, pressure, maximum random turn, fallback direction and wet pickup. These are editable starting points. Use a different include mask and material for each major surface.

The planner samples frequent, separated target colors and fits physical recipes with Studio's spectral mixer. palette_size defaults to 12 and accepts 1–48. For a restricted palette supply palette instead, an array of 1–48 eight-channel recipes in the standard mix order. The planner chooses the closest predicted RGB among these recipes. Include premixed colors you want to see. Save the returned palette and reuse it for subsequent pages and related drawings. predicted_rgb estimates a paint film. Wet mixing and the ground can change the result.

**Review a page.** Start with a small limit (1–128, default 64). Read events, preview a few with plan_marks, save a checkpoint and send the original gestures through apply. They become editable strokes. Inspect the result. Continue with next as start until next is null. Keep the target, seed, palette, masks and grid settings fixed within a pass. A sparse page can be empty. Restart at zero for a new stage. Keep pass order explicit and dry only if the painting calls for it.

**Refine selectively.** Block lays broad paint on eligible target pixels. Model halves the default diameter. Detail uses a Round at one fifth diameter. Model and detail reread current albedo and transparent coverage on each request. They select pixels with largest RGB channel error above 26 or 40 respectively, or alpha below 200. Override threshold and min_alpha in 0–255. Setting threshold also enables selective block painting. Use protect on approved passages. Include and protect use the same white selection rule as inspect_difference. Target alpha below 128 is always excluded. Stop when the image reads at delivery size.

**Steer the marks.** Diameter accepts 1–128 pixels. Spacing accepts 1–256 and defaults to half the diameter. Small spacing finds narrow accents. Seed fixes the jittered grid. A local brightness gradient supplies the edge tangent. Each path tracks the tangent every four pixels and stops at strong color changes or selection boundaries. Optional direction_map uses red 0–255 for 0–180 degrees clockwise from horizontal. Transparent map pixels fall back to image analysis. Use turn_deg from 0 to 90 to limit random deviation.

**Clip the entire brush.** plan_clip intersects an optional white mask with an optional polygon and subtracts protect. Copy its clip array to a gesture or paint_region, or to transfer.clip on an ordinary stroke. Each rectangle is [x,y,width,height] in absolute canvas pixels. Oil pickup and deposition run only inside these rectangles. Both plan_target and plan_corrections already embed local clips. The recording retains the rectangles without external files. Clips remain fixed in canvas space if a stroke moves.

Use 1–512 disjoint rectangles per clip. Split complex masks into smaller regions or reduce the target brush diameter. This is a hard boundary for untiled canvas oil. Ink, charcoal, erasing and palette marks are unsupported. Later gravity, other strokes and unrelated edits can still move paint across the boundary. Subdivided contacts can change wet transfer near detailed edges. Inspect a test patch first.

## Gesture practice

Test marks with plan_marks. Read the generated events and command count. Send the original gesture once inside apply or apply_batch. Only expanded ordinary brush events enter the recording.

```json
{"op":"plan_marks","events":[{"type":"gesture","kind":"sweep","brush":"filbert","recipe":[0,0,0,0,4,1,0,0],"path":[[20,96],[50,10],[100,72]],"diameter":18,"pressure_curve":"taper_both","speed":0.7,"pickup":0.8,"laydown":0.6,"group":"bank"}]}
{"op":"apply","events":[{"type":"paint_region","brush":"flat","recipe":[1,0,0,0,3,1,0,0],"path":[[20,20],[110,25],[105,95],[18,102]],"holes":[[[49,41],[66,45],[62,68]]],"inset":4,"diameter":9,"overlap":0.35,"direction":12,"bend":1,"variation":0.15}]}
```

Use canvas or palette coordinates. Two, three or four path points form a line, quadratic or cubic curve. Longer paths and polyline join successive points. A dab uses the first point. Recipes are eight nonnegative parts in COLOR_MIXING.md order. Omit recipe to use the brush's existing load. With a recipe, clean defaults to true and auto_flow to false. Speed controls sample timestamps in pixels per millisecond. Pressure scales the chosen steady, lift, press or taper_both profile. Use count for repeated gestures. Preview near boundaries because offsets may extend outside the requested path.

- Sweep for connected masses. Flick lifts toward a tip. Stippling places a spiral cluster.
- Rake separates parallel strokes. Scumble breaks a light deposit across offsets. Scrub reverses direction between passes. Feather repeats progressively offset lifts.
- Drag carries wet color. Wash uses low laydown. Scrape starts with a wiped palette knife and high pickup. Adjust pickup and laydown deliberately.
- Paint_region fills an even-odd polygon with alternating runs. Set kind to crosshatch for a second perpendicular pass or contour to follow the boundary. Direction is clockwise in degrees. Inset moves the path inward, negative values expand it. Bend bows runs and variation changes arc and pressure. For curved outlines supply sampled contour points.
- Holes exclude centerline spans. Leave clearance for bristles and bends. Check tight corners with plan_marks. For strict rectangular exclusions define protected regions. Split passes exceeding the existing batch limits after expansion.

## Physical mixing

```json
{"op":"mix_predict","recipe":[5,0,0,0,2,0,0,0],"mass":0.9,"target":[85,100,38]}
{"op":"apply","events":[{"type":"palette_deposit","recipe":[1,0,0,0,0,0,0,0],"path":[[80,76]],"diameter":64},{"type":"palette_deposit","recipe":[0,0,0,0,1,0,0,0],"path":[[123,76]],"diameter":64},{"type":"palette_mix","path":[[70,76],[133,76]],"diameter":25,"count":3},{"type":"palette_load","path":[[73,76],[129,76]],"brush":"round","diameter":18}]}
{"op":"palette_inventory","points":[[80,76],[100,76],[123,76]]}
{"op":"brush_state","brush":"round"}
{"op":"apply","events":[{"type":"gesture","kind":"flick","path":[[30,90],[64,28]],"diameter":14}]}
{"op":"apply","events":[{"type":"palette_gradient","recipes":[[0,0,0,0,4,1,0,0],[0,0,0,1,0,0,0,0]],"path":[[50,190],[460,190]],"count":7,"diameter":40}]}
```

Predict on a light ground and compare with the measured palette. Inventory takes 1–64 points. Mix and load disable auto flow and wipe unless clean is false. Paint without a recipe after loading. For distinct swatches use palette_swatches with one recipe per spot. Keep the path inside 512 × 256. Quantities deposited depend on load, pressure and footprint. Check actual mass before assuming a ratio.

## Named workspaces

```json
{"op":"workspace","request":{"action":"journal_start","dir":"marsh","notes":"Keep the opening in the clouds","data":{"reference":"sky.png"}}}
{"op":"workspace","request":{"action":"scene_set","name":"layout","data":{"horizon":455,"light":[1024,360],"vanishing_points":[[730,455]]}}}
{"op":"workspace","request":{"action":"landmark_set","name":"pine","data":{"anchor":[271,553],"depth":"foreground","reflection_axis":271}}}
{"op":"workspace","request":{"action":"region_define","name":"glow","bounds":[60,30,30,45],"protection":"warn","notes":"Protect the last warm light"}}
{"op":"workspace","request":{"action":"checkpoint_create","name":"sky","notes":"Check edge separation"}}
{"op":"workspace","request":{"action":"branch_create","name":"cool","from":"sky"}}
{"op":"workspace","request":{"action":"branch_switch","name":"cool"}}
{"op":"workspace","request":{"action":"journal_checkpoint","name":"cooler","notes":"Keep the upper sky"}}
{"op":"workspace","request":{"action":"checkpoint_compare","names":["sky","cooler"],"out":"choice.png"}}
{"op":"workspace","request":{"action":"journal_export","out":"progress.html"}}
```

Use one writer and a new folder for each journal. Choose distinct ASCII names with letters, digits, underscores or dashes. Scene and landmark data are editable planning notes shared by branches. Include camera, depth, registration and frame when relevant. Journal_note adds notes and data. Journal_review, checkpoint_list and branch_list return the index. Export HTML for an illustrated review or JSON for the index. Keep the whole folder for replay. Send action journal_resume with dir in a fresh session to restore the last saved active head. Explicitly checkpoint before closing. The source underlayer must remain available for imported grounds.

Checkpoint_restore takes name. Branch_create defaults to the current easel. Branch_switch and restore save the current state before replacing it. Branch_export writes a new .png or .json for a named branch. Branch_delete removes an inactive branch label and keeps its snapshots. Optional expected_revision checks the painting revision. Use render with a .pigment output for the final project. Keep plates, animation and the dedicated portrait workflow separate from single-easel journals.

Region_define takes [x,y,width,height] and protection. Observe and warn return region_contacts on intersecting submitted strokes. Protect rejects a whole paint pass if compiled dab bounds intersect, conservatively rejecting global operations. Compare tracks contacts and checkpoint_compare reports regional measurements. Region_remove takes name. These checks cover apply, apply_batch, preset_apply and plan_marks. They are painting aids, not a lock on history edits, restored snapshots, studies or manual painting.

## Experiments and techniques

```json
{"op":"workspace","request":{"action":"study_create","name":"base"}}
{"op":"workspace","request":{"action":"study_variant","name":"soft","data":{"purpose":"soft sky trial","events":[{"type":"gesture","kind":"wash","recipe":[0,0,0,1,1,0,0,0],"path":[[5,22],[95,38]],"diameter":30}]}}}
{"op":"workspace","request":{"action":"study_render","from":"base","name":"soft"}}
{"op":"workspace","request":{"action":"study_compare","names":["base","soft"],"out":"test.png"}}
```

Each study_render runs the named variant on a separate replay of from. Change one variable, give each trial a unique name and compare against the same base. Study_export also writes a comparison sheet. Preset_save stores named data with an events array and optional intent, example, palette and usage notes. Preset_load returns editable data. Review and adapt the path and recipes before using preset_apply on the current painting. Transfer a technique by saving that same data in another journal. Never apply a saved technique blindly over work in progress.

## Recovery and cancellable jobs

These features run in `--serve` on builds advertising `set_autosave` and `run_job` in capabilities. All paths are relative to the Studio process working directory unless absolute. The skill helper uses the directory where you ran `studio.py start`.

### Protect the current painting or film

Start a session and check `session_info`. With autosave off, `latest_recovery` identifies the newest candidate under the default recovery folder, if any. Review candidates before opening one. Studio never replaces a painting automatically. Save any current work before switching.

```json
{"op":"list_recovery","directory":"recovery"}
{"op":"set_autosave","enabled":true,"interval_seconds":120,"keep":3,"directory":"recovery"}
{"op":"autosave_now"}
{"op":"session_info"}
```

Autosave starts off. The example shows the defaults when enabled. The interval accepts 1 to 86400 seconds and keep accepts 1 to 32 files per run. Each enable creates a separate subdirectory. Rotation removes only old snapshots created by that run after a new file succeeds. Earlier runs remain available and consume disk space. Use a dedicated folder and keep working files outside it.

Studio saves complete native .pigment projects, including glass plates and wet paint. The timer runs while idle and checks between requests. An active operation delays the next snapshot. A snapshot can pause the next request while the GPU readback and save worker finish. Save before a long request. A crash loses changes since the last completed snapshot. Snapshots exclude undo history and external job controls.

Inspect `data.autosave` for enabled, dirty, latest and error. If a save fails, check the log, disk space and directory permissions and save manually to another destination. A clean stdin close attempts a final dirty save. Send `{"op":"set_autosave","enabled":false}` to stop future saves. Save first if dirty.

In a new session call list_recovery with the same directory. Use the returned path for open_project, check the film and save to a new working filename. Replace the example path below. Re-enable autosave for the new session.

```json
{"op":"open_project","path":"recovery/studio-example/snapshot-example.pigment"}
{"op":"plates"}
{"op":"render","out":"resumed.pigment"}
```

### Monitor and cancel

Use a new job directory separate from every output. Preflight a film with the same settings before wrapping its export request. Keep the client waiting for the normal single reply and drain stderr. For example, on a film with two compatible glass drawings run one of these requests.

```json
{"op":"run_job","directory":"jobs/film-01","request":{"op":"stream_film","out":"frames","count":9,"looped":true}}
{"op":"run_job","directory":"jobs/replay-01","request":{"op":"load_recording","path":"study.json.gz"}}
{"op":"run_job","directory":"jobs/grass-01","request":{"op":"bulk_apply","events":[{"type":"paint_grass","area":[10,10,96,96],"count":20,"seed":4,"recipe":[3,0,0,0,1,1,0,0]}]}}
```

From a second process read the progress file. To cancel, create a file named `cancel` in that job directory. The two PowerShell commands below are separate actions.

```powershell
Get-Content -Raw jobs/film-01/progress.json
New-Item -ItemType File jobs/film-01/cancel
```

Progress includes op, status, completed, total and unit. Status moves from starting to running and then completed, cancelled or failed. Total can be zero during startup. Frames count work submitted, so always check the output after the terminal reply. Cancellation is cooperative. Parsing, validation, GPU work already submitted and final encoding can take time. A late request can finish normally.

| Inner operation | After a confirmed cancellation |
| --- | --- |
| apply, bulk_apply | The completed prefix stays painted. Progress counts expanded events, including brush loads. Check the recording and current revision. Restore the pre-job snapshot for a clean retry. |
| load_recording | The previous painting or film remains open. |
| render_film, stream_film | The editable film remains available. Inspect numbered PNGs and use preflight before resuming a stream. Restart GIF and MP4 exports from the beginning. |

Use plain bulk_apply for maximum throughput. Monitored painting checks for cancellation every 64 expanded events. For atomic, undoable batches use apply_batch outside run_job. A busy server cannot accept an interrupt from another JSON request on the same pipe.

### Interpret errors

Check `ok` on every response. A failed request retains the readable `error` string and adds `details` with a code and suggestion. Common field errors include a field path such as `events[1].diameter`, allowed values and a short received value where available. Indices in field paths start at zero. Use invalid_json for malformed lines, invalid_request for unsupported syntax, invalid_field to correct inputs, revision_conflict to refresh state, cancelled for partial work and operation_failed for other errors. A preflight result can still have ready false when the request itself succeeded.

## Cross-platform checks

Follow [Browser checks](QUICKSTART.md#browser-checks-in-075) to convert a downloaded recording. Start a new --serve process in the output folder. Send the request below and verify the canvas size and stroke count before continuing.

```json
{"op":"open_project","path":"continued.pigment"}
```

From a development checkout use scripts/web-parity.ps1 with the local web build served on port 8931. Browser probes 0 and 1 return raw brush and jar bytes. Probes 2 and 3 sample canvas and palette at (200,200). These are diagnostic calls only. Use brush_state and inspect_pixel in Windows sessions.
