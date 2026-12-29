# First paintings with Claude Code, Codex or Gemini

## Browser checks in 0.7.5

On phones and tablets open Menu > Help > Install Pigment Studio while connected. Use the browser installation option where available. On iPhone or iPad try Share > Add to Home Screen in Safari. Launch the installed app online once before testing offline. Painting needs WebGPU. Portfolio media and downloads from itch.io need a connection.

Use Tools to hide the dock for a larger canvas and Light to aim the light. Rotate to put the tools alongside the painting on wider screens. Use the pen-only option when resting a hand on the canvas. Save a Windows recording before closing the app or switching to the installed copy. Offline caching stores the application files only.

Choose **Paint something** to start with a loaded brush. **Portfolio** opens separately and works without WebGPU. Play The Last Match with sound or scrub Last Train Home I under **Agent painting**. **Game assets** shows two [sprite loops](GAME_ASSET_PRODUCTION.md#sprite-loops-in-075) with individual transparent sheet downloads.

The videos are previews. Choose **Paint along** below a video to open the live flower study on a separate WebGPU canvas. Pause and change speed to inspect the pigment and stroke count. **Take over** stops the live study and leaves the marks editable. Export transparent PNG for sprites.

For an editable Windows handoff, finish the stroke and choose **File > Save Windows recording (.json)**. Keep a PNG for comparison. From the folder containing the executable and recording run the following in PowerShell.

```powershell
.\pigment-studio-ink.exe --render painting.json --out continued.pigment
```

Open continued.pigment on Windows or use open_project in a fresh agent session. Use a fresh output name each time. The recording carries committed strokes, palette, jar operations, drying and light settings. Undo history and the current tool selection stay in the browser.

Use File > New 512 px canvas for a smaller working set in a separate tab. Reload the original tab after GPU loss. Recovery uses session storage and replays completed edits only. Undo depth may change. Closing the tab, blocked storage or a full quota can lose work. Save an export before leaving.

When comparing platforms, start with the same brush, two phthalo blue dips and the same pressure. Match the palette, dry steps and jar order too. Use the automated comparison in a source checkout before judging by eye.

Use Fill Jar and tap a painted spot once. Escape cancels the pending selection. Wait for the result before clearing or undoing. Touch painting works after pen use. Enable **Ignore touch while painting with a pen** before resting a hand on the canvas. The setting ignores finger strokes until unchecked.

Export a PNG before leaving. A browser close warning depends on user interaction and cannot restore your artwork. The View menu opens its speed test in a separate tab. Keep the test visible and close that tab when finished. On a GPU error, keep the painting tab open. The app retries presentation failures, but a lost device may require restarting from an earlier export.

## Windows agent lessons

Use Pigment Studio 0.7.4 or later with local Windows shell access and DX12. Each assistant can drive the same executable through JSON over standard input. The Studio skill installer targets Claude Code. Codex and Gemini can read this guide directly. No assistant SDK or slash command is required.

## Starting prompts

- Claude Code — "/pigment Read QUICKSTART.md. Run landscape in a fresh folder, inspect inlet.png and propose one change to the horizon."
- Codex — "Read docs/QUICKSTART.md. Run palette and assets in separate new folders. Show me the swatches and contact sheet before painting more."
- Gemini — "Read docs/QUICKSTART.md. Run recover in a fresh folder with the local Studio executable. Report whether all eight frames match and show the first and fifth."

## Run a lesson

From the extracted ZIP root in PowerShell, with Python 3.9 or later, choose a new writable output folder for every run.

```powershell
python .\demos\quickstart.py landscape --out "$HOME\inlet-study"
python .\demos\quickstart.py all --out "$HOME\studio-lessons"
```

From a source checkout use `python .claude/skills/pigment/scripts/quickstart.py all --studio target/release/pigment-studio-ink.exe --out target/lessons`. From an installed skill use `python scripts/quickstart.py recipe --out "$HOME\copper-study"` inside the skill folder. An explicit --studio path takes precedence over PIGMENT_STUDIO and automatic discovery.

| Lesson | What to look for inside its subfolder |
| --- | --- |
| landscape | Inspect inlet.png for the change from soft mist to sharp foreground grasses. |
| palette | Read mixes.png down each column. The top row is yellow, white, ultramarine, burnt sienna and red. The next rows explore mixtures and tints. |
| animation | Compare frames 1 and 5 in frames. Two drawings and three in-betweens per direction make an eight-frame loop. |
| resume | A second process opens loop.pigment, moves the second pose in whole pixels and saves continued.pigment and a new sequence. |
| assets | Pick a surface from library.png. Each of the ten painted game material studies has its own PNG, native project and recording. Check seams before tiling. |
| recipe | Edit the copper light weights in the script. Compare the two seeds in variations.png. Load copper.json into another painting. |
| recover | Simulate interruption by copying four good frames to partial. Reopen the project, resume at frame 5 and compare all eight PNGs byte for byte with frames. |

If a run fails, retain the output and read the failed operation and details. For a real interrupted export use the original unchanged project and settings. Check the existing sequence before resuming. See [film safeguards](PRODUCTION_ANIMATION.md). A native .pigment file preserves the editable film. A .json.gz brush recording captures a painting pass.

## Direct protocol without Python

Run `pigment-studio-ink.exe capabilities --json` and check for list_recipes. In a fresh `--serve` process send one line at a time. Wait for ok before continuing. Choose unused output filenames.

```jsonl
{"op":"list_recipes"}
{"op":"get_recipe","id":"sunlit_water"}
{"op":"set_canvas_size","width":256,"height":144}
{"op":"plan_marks","events":[{"type":"paint_recipe","recipe":"sunlit_water","seed":17}]}
{"op":"bulk_apply","events":[{"type":"paint_recipe","recipe":"sunlit_water","seed":17}]}
{"op":"render","out":"study.png"}
{"op":"render","out":"study.pigment"}
```

list_recipes returns data.size and data.recipes with IDs, names, stroke counts and layer tools. get_recipe returns an editable data.event. Change data.event.recipe.layers, then pass data.event.recipe to save_recipe. The ZIP also includes versioned files in demos/recipes for load_recipe. See [procedural controls](PROCEDURAL_PAINTING.md).

- Landscape — storm_clouds, distant_mist, salt_marsh_grass, broken_color_meadow, autumn_foliage
- Water — sunlit_water, ocean_foam
- Surfaces — short_fur, weathered_stone, aged_wood

Each patch starts at 256 by 144 pixels. Fit the scaled rectangle plus offset inside the canvas and keep scaled diameters at least one pixel. Plan one starter per request. Apply the original event once. Inspect the result before layering more. Hold seeds fixed across frames. Assign unique layer groups when copies must move independently.
