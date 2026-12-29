# Changelog

All notable changes to Pigment Studio are documented in this file.

## [Unreleased]

### 0.7.5 Browser installation

- Added a standalone web app, offline painter cache and touch layout with collapsible menus, lighting and tools.

### 0.7.5 Phase E

- Added an on-demand portfolio with The Last Match and Last Train Home I. Step through 32 frames of Harbour Light and Marsh Wind and download each transparent sprite sheet. The gallery works without WebGPU.

### 0.7.5 Phase D

- Watch a flowering branch or three game pickups painted in a separate tab. Pause, change speed or take over. Save the strokes as a Windows recording and continue painting on desktop.

### 0.7.5 Phase C

- Reduced WebGPU storage requirements to eight bindings. Added a 512 px canvas and recovery of completed edits on same-tab reload when session storage is available.

### 0.7.5 Phase B

- Shared oil brush, jar and history rules between Windows and the browser. Added automated canvas, palette and paint-state comparison.

### 0.7.5 Phase A

- Isolate the browser speed test, guard jar sampling, submit pending paint before inspection and restore finger painting after pen use.
- Reconcile browser brush loads with GPU paint, retry presentation and limit retained interactive undo memory.

- Add a browser prototype in `crates/pigment-web`. It paints with the six oil brushes and pen pressure through WebGPU, using the desktop's stroke code and shaders. It has the mixing palette, custom jars, a light pad and PNG export with an optional transparent background. The page has the layout of the Windows app.
- Fill Jar no longer makes an empty jar from a spot without paint. It says so and waits for another tap.
- Fill Jar samples the right spot on the palette when the canvas is narrower than 512 pixels.
- Contributions are now bug reports, testing and ideas. The project no longer accepts pull requests.

## [0.7.4]

- Browse ten starter recipes with list_recipes and get_recipe. Follow [seven lessons](docs/QUICKSTART.md) with Claude Code, Codex or Gemini.

- Opt into rotating .pigment recovery snapshots in --serve. Discover earlier saves with list_recovery and reopen them with open_project.
- Monitor and cancel painting, recording replay and film exports with run_job. Failed requests include structured details alongside the existing error string.

- Check session_info, estimate_film and preflight_film in --serve. Plate replies warn when retained drawings reach 70%, 85% and 95% of the budget.

- Reopen editable .pigment projects in --serve with open_project (also load_project).
- See used, remaining and maximum drawing bytes in plates. Invalid plate and drawing offsets identify the offending coordinate and require whole pixels.

- Skip oil reflections on bare linen while preserving the canvas texture under raking light.
- Skip spectral body color when inspecting reflections alone.
- Add a repeatable DX12 relighting benchmark and CPU comparison for neural gloss. See [measurements](docs/PERFORMANCE_074.md).

## [0.7.3]

- Stream temporary in-betweens from one animated plate to GIF, MP4 or numbered PNGs.
- Reuse static artwork, encode PNGs in parallel and resume a sequence from a chosen frame.
- Follow the streaming examples in /pigment and guide PRODUCTION_ANIMATION.md.

## [0.7.2]

- Paint grass, foliage, fur, water, clouds, texture and scumble with seeded oil strokes.
- Save layered recipes with brush, pigment and lighting settings. Reuse them at different scales and positions.
- Find the new examples in /pigment and guide PROCEDURAL_PAINTING.md.

## [0.7.1]

- Prepare ordered painting passes in the background with optional stroke reporting, checkpoints and CPU/GPU timing.
- Run independent recorded assets through a resumable Windows PNG queue. Inspect live progress, pause work and verify completed outputs before resuming.
- Discover the new tools through capabilities, the bundled painting guides and /pigment.

## [0.7.0] - 2026-12-28

- Paint on separate glass plates and move them without disturbing the background.
- Animate frame by frame with onion skin, held drawings and automatic in-betweens.
- Move the camera, zoom in and give plates different depths for parallax.
- Export a looping GIF, an MP4 film or a numbered PNG sequence.
- Move, bend or delete finished strokes. Group strokes into parts to pose them together.
- Agents can edit strokes and animate a scene in their own session or on your open canvas.
- Studio starts faster and shows each shader loading beside an animated brush.
- Projects from 0.5.0 and 0.6.0 open normally. Save a copy before adding plates, which require 0.7.0.

### Painting and animation

Each glass plate holds its own wet paint. Thin strokes tint the picture underneath. In the strip below the canvas, copy, hold and reorder drawings. Turn on **Onion** to see the previous drawing in red and the next in blue. **In-betweens** paints the steps between two poses. For camera moves, give nearby plates a shorter **Distance** so they move faster than the background.

Choose **File → Share Painting → Film** to export. Projects with plates use `PIGMENT5`. Other paintings stay `PIGMENT4`.

### Startup, saving and playback

- Compiled shaders ship with the download. A brush paints across the startup window and studio jokes rotate during longer starts. An untouched painting now uses close to no processor time.
- Studio saves and opens long films one drawing at a time to use less memory. If there is too little memory to save, the painting stays open and the earlier file stays intact.
- Fixed a new painting showing dried paint from the previous one when both had the same size.
- A failed recording load keeps the current painting and its glass plates. Moving a later stroke on glass no longer brings back a deleted stroke.
- Checkpoints and native projects can span multiple GPU buffers. Long recordings release imported underlayers as they go.
- Ink runoff now matches between headless rendering and agent sessions, including strokes sent in separate requests.
- Glass paintings and camera views keep uncovered paint visible even under more than 510 coats.

### Agents and tools

- Long recordings use less memory, and a second recording can load in the same session.
- Added **Help → Add /pigment to Claude Code** and `skill install`. Studio adds its painting skill to Claude Code and keeps it up to date.
- Agents can use glass plates, frames, in-betweens, the camera and film export, in their own sessions and on your open canvas. `capture` can show the onion skin or the view of the camera.
- Agents can read, move, turn, bend, redraw and delete finished strokes, alone or as a named part, in one undoable step with `change_strokes`, `read_strokes` and `undo_strokes`. An attached agent can work on the stroke you clicked with **Move stroke**.
- The painting guide explains how to change finished strokes, and how to stop or use the paint that brushes carry between them.
- Added `--benchmark-plates` to measure painting over glass plates.

## [0.6.0] - 2026-12-24

- Added in-app updates. When a new version is out, **Update available** appears in the toolbar. Studio downloads it, checks its signature, offers to save your painting and restarts. If the new version does not start, the previous one comes back.
- Added gold and silver paint under `Atelier Rack → Metallic & Interference`. It mixes with other pigments and catches the light along the direction of each brush stroke.
- Added three interference mica pigments whose color changes with the light.
- Added `File → Share Painting`: save a painting as an animated GIF with moving light, or as one offline HTML file that people can tilt in a browser.
- Added a **Light** pad for placing the studio light, and gold, silver and mica previews of the whole canvas.
- Added `File → Open Recent`. Studio now asks before an unsaved painting is replaced or closed, and restores canvas tilt and neural gloss when a painting opens.
- Paintings from 0.5.0 open normally. Project files are now `PIGMENT4`, so 0.5.0 cannot open paintings saved in this version.
- Fixed strokes painting behind floating windows and open menus, and brought back the 4K demo.
- Agents: added a built-in painting guide, pigment recipes for screen colors with `mix`, a layered portrait workflow, tilt sweeps, lighting control and stroke reports. A batch with an invalid event now changes nothing, and unknown fields are rejected.
- Fixed memory growing during long `--serve` sessions.
- The About window shows the version number.

## [0.5.0] - 2026-12-11

- Added engine texture sets: `File → Export → Texture Set for Game Engine…`, `--texture-set` and the serve `texture_set` op write 16-bit albedo, normal, height and specular maps, a packed roughness file and a manifest for Unreal, Godot, three.js, Blender and Unity URP/HDRP.
- Added `albedo`, `roughness` and `specular` render modes and a `--bit-depth 16` option for every PNG export.
- Neural gloss is now on by default. Recordings carry `neural_gloss` and canvas tilt so headless renders match the desktop; older recordings replay unchanged.
- Added per-pigment sheen: paint carries a mass-weighted reflection strength and roughness through mixing, brush transfer and saves, and each rack row has a pen-friendly sheen chip. Project files are now `PIGMENT3`; older files cannot be opened.
- Replaced angle masks with prefiltered studio environment lighting, with canvas tilt, perspective panel reflections and diagnostic notes that capture screenshots and rendering context.
- Added the Classic Landscape, Old Masters and Modern High Chroma pigment collections.

## [0.4.0] - 2026-12-02

- Redesigned the painting workspace with a left-side canvas, a right-side workbench, illustrated brush cards, a loading splash, and a branded Windows title bar.
- Added three independently loadable and cleanable Flat brush lanes, live paint meters, and a wipe rag that shows the pigment removed.
- Added the eyedropper to Fill Jar and made new jars easier to reach in narrow windows. Dry now shows a confirmation and names its undo step.
- Added Shift-hover tablet panning, Shift-drag mouse panning, and Space to toggle the workbench dock. The FPS overlay starts off.
- Added the Traditional Portrait pigment collection, separate Auto Flow supplies, and optional live painting agent attachment and Codex chat.

## [0.3.3] - 2026-11-30

### Added
- **`[` / `]` Brush Size Hotkeys & Live Cursor Ring:** Proportionally resize the active brush (`4..=300 px` oil, `4..=128 px` Splatter droplets, `2..=48 px` Charcoal) from the keyboard, with a live zoom-scaled dual-contrast cursor ring over the canvas.
- **`File → Open Demo` Submenu:** One-click access to both **Studio Essentials Mixing Matrix (1024×1024)** and **4K UHD Mixing Matrix (3840×2160)**.
- **FPS HUD Preset & Gravity Readout:** Displays the active Splatter preset name and Gravity status in the viewport performance HUD.
- **Recording Format `v3` & Gravity Step Recording:** Live Gravity Drip steps are coalesced and saved as `gravity_step` events; `v1` and `v2` recordings automatically upgrade with `legacy_sweep: true` for exact quadrature parity. Updated [docs/recording-v1.schema.json](docs/recording-v1.schema.json) and [docs/RECORDING_FORMAT.md](docs/RECORDING_FORMAT.md).

### Fixed
- **Pen-Lift Puddle Fix:** Enabled swept-capsule mode for **Soft Mop** in `Studio::start_stroke` and ignored stationary pressure drops (`sample.pressure < pressure_at_dab`) so lifting a stylus off a drawing pad stops cleanly without stamping a puddle.
- **`--serve` & `--batch` Multi-Resolution Fixes:** Fixed `replay_from` checkpoint byte size, `InspectPixel` bounds, and `import_underlayer` sizing for non-`1024×1024` canvases; added recording rollback on failed edits; and reset omitted canvas sizes back to `1024×1024` instead of inheriting the previous job's dimensions.

## [0.3.2] - 2026-11-27

### Added
- **4K UHD & Custom Canvas Dimensions (`128 × 128` to `4096 × 4096`):** Dynamic `Canvas → Canvas Size…` dialog, adaptive undo history, `--benchmark-size WxH`, and full `.pigment` / recording support.
- **Jackson Pollock Splatter / Sling Tool:** Velocity- and whip-driven ballistic paint splatter and poured enamel strings with 5 one-click presets (*Pollock Whip*, *Fine Mist*, *Heavy Enamel*, *Dry Flick*, *Matrix Plow*), inline **Gravity Drip** toggle, and up to `128 px` droplet size.
- **GPU Paint Gravity & Viscosity Simulation:** Mass-conserving real-time WGSL drip and flow with 6 viscosity presets and directional tilt.
- **Live Diagnostic FPS / Perf HUD:** Viewport overlay (`⚡ FPS · ms · W×H · Tool`) toggleable via `View → Show FPS / Perf HUD` or the toolbar `⚡ FPS` pill.
- **4K UHD Mixing Matrix Demo:** Added `3840 × 2160` 8×8 Kubelka-Munk swatch graph (`uhd_mixing_matrix_4k.pigment`).
- **MIT `pigment-engine` Crate & Blender Extension:** Extracted core Kubelka-Munk / WGSL library (`crates/pigment-engine`) and native C-ABI Blender 4.2+ bridge (`crates/pigment-blender`).

### Changed
- **280–450 FPS Across Every Brush at 4K UHD:** Extended single-dispatch swept-capsule optimization to **Soft Mop** (`3.37 ms / ~297 FPS`) and tuned directional sweeps for **Palette Knife** (`2.22 ms / ~450 FPS`), **Round** (`2.54 ms / ~394 FPS`), **Fan** (`3.38 ms / ~296 FPS`), **Filbert** (`3.50 ms / ~286 FPS`), and **Flat** (`3.52 ms / ~284 FPS`).
- **Larger Oil Brush Sizes:** Expanded oil brush maximum diameter from `96 px` to `300 px`.

## [0.3.1] - 2026-11-26

### Added
- **Swept Brush Physics & `--serve` Tier A Agent Pipeline:** Continuous swept-capsule strokes for Round, Flat, Filbert, Fan, and Palette Knife, plus persistent `--serve` JSON-RPC editing, spatial inspection, and multi-mode `--render` (`color`, `height`, `normal`, `transparent`). See [docs/DEVLOG_v0.3.1.md](docs/DEVLOG_v0.3.1.md).

## [0.2.0] - 2026-11-25

### Added
- **Game-Asset Exports:**
  - **Transparent PNG:** Exports the Paint layer with coverage/mass-derived alpha and hue-preserving linear un-premultiplication (excluding white gesso and reference/sketch layers).
  - **Height & Normal Maps:** Exports Phase 3 Impasto surface height (grayscale PNG) and central-difference tangent-space normal maps (PNG).
  - **Palette Export:** Exports occupied custom jars (pigment masses, ratios, sRGB, and hex) to JSON or GIMP/Krita `.gpl` palettes.
- **Seamless Tiling Mode (`T`):** Toroidal coordinate wrapping for oil, ink, and charcoal strokes as well as 3D Impasto surface normals across the 1024×1024 canvas edges.
- **3-Layer Studio Stack (Reference → Sketch → Paint):**
  - **Reference Layer:** Non-destructive PNG reference import (`File → Import Reference Image…`), `👁 Ref` visibility toggle (`R`), and opacity control.
  - **Sketch Layer:** Dedicated charcoal/graphite buffer with **Charcoal Pencil** (pressure-sensitive linen-tooth grain), **Charcoal Eraser**, opacity control, and undo support.
  - **Layers Panel:** Workbench dock panel to switch active target (**Paint** vs. **Sketch**), toggle visibility, adjust opacity, and clear individual layers.
- **JSON Stroke Recording, Replay & Headless CLI:**
  - Live `pigment-studio-recording-v1` JSON recording with **Save/Replay Recording (JSON)…**.
  - Headless DX12 CLI rendering: `--render <recording.json> --out <output.png> [--mode color|transparent|height|normal]`.
- **64-Step Deep Undo (`Ctrl+Z`):** Combines the 8-slot GPU snapshot ring (with lazy buffer allocation) and deterministic recording replay for up to 64 undo steps.
- **`.pigment` Project Save & Load (`Ctrl+O` / `Ctrl+S` / `Ctrl+Shift+S`):** Lossless `PIGMENT1` binary container with `u32` PackBits RLE compression for all GPU buffers, workbench state, layers, lighting, and stroke recording.
- **Traditional Menu Bar & Quick-Bar:** `File`, `Edit`, `Canvas`, `Layer`, `Tools`, `View`, and `Help` menus, `Keyboard Shortcuts…` and `About` dialogs, and a compact quick-bar for frequent painting actions.

### Changed
- Updated [ROADMAP.md](ROADMAP.md) and [TASKS.md](TASKS.md) with the community feedback roadmap and completed milestones.

## [0.1.0]

### Added
- Initial open-source release under `GPL-3.0-only`.
- 31-band Kubelka-Munk spectral mixing, Saunderson surface boundary optics, and 20-pigment Atelier Rack.
- `Dry canvas` (`Ctrl+D`) optical strata transfer, 3D Impasto relief & studio lighting, fluid ink simulation, Win32 `WM_POINTER` stylus input, and pinned diagnostic notes.
