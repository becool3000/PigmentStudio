# Current tasks

- [x] Pocket 0.7.5 local preview. Separate PWA and build, six pigments, one round brush, 384 × 576 portrait canvas. Chrome touch emulation passed offline PNG equality and undo. Physical device validation pending.

- [x] 0.7.5 PWA implementation. Chrome and Edge passed six emulated touch sizes, offline reload, canvas equality and continued painting. Validate installation, pressure and rotation on physical phones and tablets before promotion.

- [x] 0.7.5 Phase E. Portfolio with film, timelapse and two oil studies of 32 frames each. Verified transparent borders and regenerated events for all 64 frames. Chrome and Edge passed playback, stepping, mobile width and downloads. 17 targeted desktop tests passed. Release 120 Hz p95 was 2.77 ms for 1,198 presented frames.

- [x] 0.7.5 Phase D. Live flower and game pickup studies, pause, speed, takeover and Windows recording download. Verified 512 px browser JSON to native PNG within 1/255 and reopened a converted project with two strokes. Edge forced device destruction and recovery passed. Targeted desktop tests passed (17). Release 120 Hz p95 was 4.34 ms for 1,183 presented frames.

- [x] 0.7.5 Phase C implementation. Eight storage bindings, compact canvas and same-tab recovery. Chrome passed reload with palette, jar, stroke and undo. Hardware validation below remains open.

- [x] 0.7.5 Phase B. Shared oil tools and DX12/browser parity check. Chrome passed 29 actions with eight retained undo steps and maximum channel delta 1.

- [x] 0.7.5 Phase A. Isolated browser benchmark, guarded jar sampling, fresh inspection, GPU brush load feedback, touch controls, presentation retries and memory-budgeted interactive undo. Passed 16 targeted desktop tests and the Chrome and Edge regression runs. Browser p95 was 14.8 and 15.3 ms respectively with synthetic input. The desktop 120 Hz benchmark presented 1,196 of 1,200 frames at 2.73 ms p95.
- [ ] Validate 0.7.5 on physical pen and touch hardware, Windows scaling at 100% and 150%, delayed desktop jar cancellation, integrated GPUs, Firefox, Safari and actual driver resets.

- [x] Browser prototype. Six oil brushes, eight pigments, pen pressure, undo, dry and clear on a 1024 × 1024 canvas. A 32-event painting with all brushes, wet mixing and a glaze matched the DX12 render within 1/255 on every pixel (99.97% identical). The 120 Hz stroke ran at 60 frames per second on the RX 5700 XT in Chromium 156, 13.2 ms median and 20.9 ms p95 from input to finished paint. Desktop renders kept their bytes, all 211 enabled tests passed (three needed a rerun alone after running out of graphics memory) and the release 120 Hz benchmark measured 2.79 ms p95.
- [x] Browser prototype: mixing palette, light pad, PNG export and the desktop's layout. A 22-event painting with palette mixing, clean-brush pickup and a moved light matched the DX12 render within 1/255 on every pixel, as color and as transparent PNG. The 120 Hz stroke stayed at 60 frames per second, 13.2 ms median and 20.7 ms p95 from input to finished paint, also while the light moved. All 211 enabled desktop tests passed.
- [x] Browser prototype: Fill Jar and custom jars. A 38-event painting that fills, empties, refills and dips jars matched the DX12 render within 1/255 on every pixel.
- [x] Fill Jar refuses spots without paint, in the Windows app and the browser. The wet and dried paint is read back first, with the same check in both. It also reaches the whole palette beside a canvas narrower than 512 pixels.
- [x] Pen feel of the first browser prototype, tried by the owner.
- [ ] Mix on the browser palette with a real pen and check the light pad on a touch screen.
- [ ] Try the browser prototype in Edge, Firefox and Safari, and on a laptop with integrated graphics.

- [x] 0.7.4 Phase C. Ten embedded starter recipes and seven runnable lessons for Claude Code, Codex and Gemini. Verified nine targeted tests, four DX12 scripts, all lessons and a staged package recipe run. Release 120 Hz benchmark measured 4.19 ms p95 with 1,184 presented frames from 1,200 samples. Manual tablet, scaling and assistant client checks remain.

- [x] 0.7.4 Phase B. Headless native recovery, structured errors and cancellable jobs. Verified 18 targeted tests, recovery after process termination, monitored film and paint cancellation, concurrent status reads, helper save retry and embedded guides. Final 120 Hz release benchmark 3.11 ms p95, 1,185 presented frames from 1,200 inputs.

- [x] 0.7.4 Phase A. Headless session diagnostics, drawing forecasts, pressure warnings and film preflight. Verified 18 targeted tests and three DX12 scripts. Release 120 Hz p95 across four runs was 5.20, 16.83, 3.42 and 2.74 ms. One run exceeded 16.7 ms. Background CPU load was elevated afterward, but causality is unconfirmed.

- [x] Community film feedback. Report retained drawing memory, name invalid offset coordinates and reopen native projects in --serve. Two-session DX12 resume and streaming checks passed. After the Rain VIII matched its original PNG byte for byte. Release 120 Hz p95 2.14 ms, 1,199 frames from 1,200 samples.

- [x] 0.7.4 optimize relighting and check neural gloss against CPU math. Six matching images, 11 DX12 checks and four engine tests passed. Release 120 Hz p95 2.16 ms. See [measurements](docs/PERFORMANCE_074.md).

- [x] 0.7.3 stream interpolated animation on one glass plate. DX12 matched all eight editable frames and resumed PNG output. Watcher completed 20 frames from 1600x900 artwork at 720x405, peak process working set 5.48 GiB (not a VRAM measurement). Release 120 Hz benchmark p95 3.35 ms over 1,200 samples.
- [ ] Check pen response and display scaling at 100% and 150% with the 0.7.4 build.

- [x] 0.7.2 procedural oil and reusable recipes. Seven seeded tools expand into editable strokes. DX12 verified deterministic replay, seed changes, transformed layered recipes, clipping and invalid input rejection.

- [x] Defer headless canvas shading until the pass ends. Verified 26 targeted tests, exact VII output, queue worker recovery and 2.76 ms p95 on the release 120 Hz desktop benchmark. See [measurements](docs/PERFORMANCE_071.md).
- [ ] Check the foreground queue handoff while painting with a tablet at 100% and 150% scaling.

- [x] Phase 5B. Persistent Windows workers, automatic concurrency, memory and foreground checks, progress, pause and restart, verified PNG publication.

- [x] Phase 5A for 0.7.1. Profile bulk passes, prepare strokes off-thread, index appended IDs and make intermediate checkpoints optional.

- [x] Phase 4 scene grids and palettes, flicker checks, film lighting and transparency, pigment transitions, directional metal and shared foreground ink.

- [x] Phase 3 target-guided oil planning, material presets, form-following marks, selective refinement and physical clips.

- [x] Phase 2 headless difference and coverage masks, selective repair planning, tile inspection and delivery previews.

- [x] Phase 1 production guides, session diagnostics, gzip recordings and canvas area wording.

Agent painting tools are implemented in source. See [Agent tools](docs/AGENT_TOOLS.md) for the inspection, gesture and workspace protocols. Hands-on validation remains for the Studio Inspection window with a pen and mixed display scaling.

Status: v0.1 prototype is implemented and passes all automated tests and benchmarks. Ready for hands-on pen tablet validation and new feature implementation.

## Neural appearance research

- [x] Add estimated sheen categories to every built-in pigment and expose editable, persistent defaults in its Info dossier. The catalog marks all values as estimates with low confidence; changes are saved under local app data and can be reset.
- [x] Map each sheen category to bounded reflection strength and microfacet roughness. These are lighting inputs and do not alter pigment mass or spectral mixing.
- [x] Apply the eight-channel sheen profile to wet and dry canvas lighting, weighted by the paint masses at each pixel. The mapping follows the existing simulated color recipes, so it is an approximation when different catalog pigments share a recipe.
- The DX12 sheen-only lighting test, wet/dry gloss angle sweep and oil workbench mass-conservation test passed on the RX 5700 XT. Neural gloss benchmark measured 5.41 ms p95 with 1185 presented frames from 1200 samples.
- [x] Audit the physical and display pipeline, screen model releases and licenses, and measure the active-painting DX12 baseline on the RX 5700 XT.
- [x] Add a session-only **Experimental neural gloss** toggle under **3D Impasto & Studio Light** on the research branch. The fused WGSL prototype uses 26 hand-authored parameters to predict bounded specular strength and lobe width. The DX12 test verifies changed highlights, deterministic output, identical wet paint and brush state, and byte-identical restoration when disabled.
- [x] Make neural gloss the default in the desktop app and benchmarks. The toggle is now labeled **Neural gloss**, and `--conventional-gloss` starts with it off; `--neural-gloss` is now a no-op. Not yet rebuilt or benchmarked. Test rigs still construct with it off.
- [x] Repair five stale DX12 tests: slice tests read 8-float pixels from the 12-float atlas, the soft mop test sliced 32 of 48 bytes, the tilt test required bright reflections at 45° pitch despite the environment decision, and the mixing matrix demo was a `PIGMENT1` file. The matrix demo was regenerated as `PIGMENT3` and the old-project rejection test now uses the `PIGMENT2` orangegen demo. All 87 tests pass.
- [x] Move sheen selection from the pigment dossier to a pen-friendly chip on every Atelier Rack row, with a six-category menu, edited marker and reset. Built and type-checked; hands-on pen and DPI check pending.
- [x] Make headless renders match the desktop: recording lighting can carry `neural_gloss` and `canvas_tilt_deg`, applied and reset for every replay, serve session and batch job. Absent fields keep older recordings pixel-identical, and desktop-saved recordings write both explicitly. Reflection-only stays a desktop debug view.
- [x] Add 16-bit PNG export for every mode (`--bit-depth 16`, `bit_depth` on serve `render` and batch jobs). A generated `rgba16uint` variant of the display shader packs full-precision unorm samples in a transient pass, so the live 8-bit display path is untouched. First step toward engine-ready PBR texture sets.
- [x] Add `albedo`, `roughness` and `specular` export modes for engine-ready texture sets. Lighting and the maps share one `surface_material` shader function, so the maps follow the same paint coverage and optional neural adjustment as the render. DX12 tests check the maps against known loaded materials and that albedo ignores light and tilt.
- [x] Add engine texture sets: `--texture-set` and the serve `texture_set` op write 16-bit albedo, normal, height and specular maps with the packed material file for Unreal, Godot, three.js, Blender, Unity URP or Unity HDRP, a lit preview and a manifest. Profiles only reorder channels on the CPU. DX12 tests check every profile's packing and normal convention. Importing into each engine is still a hands-on check.
- Prototype benchmark at 1024 × 1024 on RX 5700 XT: the conventional and `--neural-gloss` runs measured 8.63 ms and 3.99 ms paint-frame p95 respectively. Both passed the 16.7 ms target. The runs presented different frame counts and do not isolate inference cost.
- [x] Add a two-axis tilt pad and a directional microfacet gloss experiment. Compare the dry upper and wet lower strokes in [the gloss demo](demos/brush-comparison/gloss-swatches.json). Run it with `--neural-gloss --replay demos/brush-comparison/gloss-swatches.json`.
- Reproduce the controlled angle sweep with `cargo test --locked dx12_gloss_angle_sweep -- --nocapture`. At the 15° mirror tilt on the RX 5700 XT, the mean linear specular luminance over the wet test patch rose from 0.00985 to 0.15501. The hybrid response at 7.5° and 22.5° was 0.01108 and 0.01144, and the dry response at 15° was 0.00227. The sweep subtracts a sheen-disabled render at every angle to remove changes in diffuse lighting. Values come from decoding the 8-bit display output.
- Both DX12 gloss tests passed. With flat canvas orientation, the 1024 × 1024 desktop benchmark measured 10.80 ms conventional and 7.04 ms hybrid paint-frame p95. Both met the 16.7 ms target. The workload does not measure full-canvas relighting while dragging the tilt pad.
- [x] Support painting on the tilted preview. Pointer samples map back to canvas coordinates before stroke processing, and brush cursors and note pins follow the same projection. Automated coverage checks extreme angles, rectangular canvas geometry and simulated 150% scaling.
- Tilted input mapping and both DX12 gloss regressions passed. The flat 1024 × 1024 hybrid desktop benchmark measured 8.04 ms p95 with 1199 presented frames from 1200 inputs.
- [x] Filter canvas linen weave out of the neural wet-film reflection normal as paint coverage builds. Diffuse/raking texture remains visible; a DX12 regression checks that woven ground does not add high-frequency variation to the wet highlight at a 15° tilt.
- The woven-ground highlight regression and wet/dry angle sweep passed on the RX 5700 XT. The hybrid 1024 × 1024 120 Hz benchmark measured 11.05 ms p95 with 1103 presented frames from 1200 inputs.
- [x] Capture a canvas screenshot and debugging context with each new pinned note or F12 diagnostic note. Store shareable evidence beside the existing notes index and keep previous notes readable.
- Both DX12 note tests passed, including screenshot crop and color channel validation. The flat 1024 × 1024 hybrid painting benchmark measured 10.07 ms p95 without a note capture in progress.
- [x] Add **Copy note** to the pinned note and Notes Manager for pasting the report and its local screenshot location into chat.
- [x] Send copied note reports to the native Windows clipboard so they are available outside Studio.
- [ ] Collect GPU-only pass timestamps, idle and residency baselines. Evaluate trained weights on held-out paint references.
- See [Phase 0 discovery](docs/NEURAL_APPEARANCE_PHASE_0.md) for measurements, limitations and acceptance gates.

## Painting workspace refresh

- [x] Show a draggable loading splash during Windows workbench startup.
- [x] Show individual progress for the eight paint shaders and two interface shaders on the splash, with a moving brush and rotating studio jokes.
- Verified the splash on fresh and cached starts, including out-of-order completions. The parallel progress test, four cache tests, DX12 oil workbench and gloss angle sweep passed on the RX 5700 XT. The 120 Hz release benchmark measured 7.58 ms p95 with 1187 of 1200 frames presented. Hands-on dragging, pen input and 150% display scaling remain unchecked.
- [x] Tint the translucent spinning cursor with loaded brush color, with gray marks for an empty brush and a visibility toggle in the pinned brush controls.

- [x] Put the canvas on the left and group pigments and painting controls on the right.
- [x] Apply the reference mockup's charcoal, bronze and teal styling, with compact pigment swatches and brush cards.
- [x] Add the toolbar wordmark and shaded brush profiles.
- [x] Show live Flat brush lane colors and amounts and allow independent dipping and cleaning.
- [x] Show a paint stain on the wipe rag and the remaining paint on the brush tip after a swipe.
- [x] Add an eyedropper icon to the Fill Jar sampling button.
- [x] Confirm drying at the canvas edge and name its undo step.
- [x] Pin size and brush cleaning controls and reveal newly filled jars in the narrow layout.
- [x] Keep the brush rack visible when maximized and brand the Windows title bar.
- [x] Place the mixing palette above brush maintenance and the brush rack below it.
- [x] Add Shift-hover pen panning and Space dock visibility. Start with the FPS overlay off.
- Maximized layout validation: the palette and all six brush cards were visible in the 1920-pixel-wide workbench, and the title bar displayed the two-stroke icon. The DX12 reservoir test passed and the 120 Hz benchmark measured 9.63 ms p95.
- Workbench validation: checked the pinned controls in Paint, Pigments, and Ink Pen. Sampling a red palette swatch opened Pigments with the new red jar visible. The DX12 jar test passed and the final 120 Hz benchmark measured 7.59 ms p95.
- Dry validation: the confirmation cleared after three seconds in the release workbench, and Undo kept its drying label until invoked. The DX12 layer separation and undo test passed. The 120 Hz benchmark measured 3.62 ms p95.
- Rag validation: DX12 verified split stain colors, proportional wipe, and load-preview restoration on Undo. A mouse swipe in the release workbench left a red stain and reduced the Round load from 25% to 15%. The Flat 120 Hz benchmark measured 7.50 ms p95.
- Split-load validation: DX12 verified lane isolation and Undo. The suite passed 67 tests in parallel and the five DX12 memory failures passed in a sequential retry. The release Flat 120 Hz benchmark measured 8.43 ms p95 against 8.87 ms on the preceding build.
- [ ] Check the new layout at different Windows display scales and verify pen input on hardware.

## First priority — Windows validation & regression verification

- [x] Implement DX12 compute shader paint pipeline and Kubelka-Munk spectral mixing.
- [x] Wire up Win32 pointer subclassing for stylus pressure, position, and palm rejection.
- [x] Implement round brush, flat brush with 3-lane transfer and angle control, and ink pen dripping.
- [x] Build mixing palette, jar dipping/dabbing, wipe rag, rinse cup, swatch strip, and 8-level undo.
- [x] Implement PNG export and synthetic 120 Hz benchmark.
- [x] Run automated test suite (`cargo test --locked`) and verify clean clippy/build.
- [x] Eliminate extra console window on startup with Windows GUI subsystem.
- [x] Open Studio with the captured first-launch layout and restore the last normal window within the available Windows work area.
- [x] Implement 4-dip (25% step) brush capacity with tip-inward reservoir fill.
- [x] Add brush card mini progress bar, live percentage readout, and multi-lane paint hue rendering.
- [x] Streamline brush maintenance: Wipe rag knocks off 10% per swipe; Clean brush clears to 0%; remove Rinse cup.
- [x] Give Clean brush a 44-point, full-width target below the wipe rag.
- [x] Always send a GPU clear from Clean brush and keep separate pigment reservoirs and rack previews for the six oil brushes.
- [x] Scaled brush capacity 10x (184,000 max load) for long, multi-stroke painting runs.
- [x] Scaled mixing palette dab volume 10x (45.0 mass per pixel) for deep, reusable paint puddles.
- [x] Implemented "Fill Jar" and functional Custom Jars (up to 64 slots) with dipping, dabbing, and safe deletion.
- [x] Expanded workbench to an 8-slot Atelier Active Rack with live optical GPU jar rendering.
- [x] Implemented The Paint Cabinet with 3 drawers (Studio Essentials, Natural & Historic, Precious & Mythic) containing 20 curated historical, scientific, and precious pigments.
- [x] Built tactile game-inventory drag-and-drop system and 1-click slot equipping with golden drop-target indicators.
- [x] Added Curator's Dossiers showing real-world valuations, pigment codes, opacities, and historical/scientific lore.
- [x] Replaced the Paint Cabinet and equip slots with one scrollable, 20-pigment Atelier Rack. Removed Dab buttons from built-in and custom jar rows so artists place paint on the palette with the loaded brush.
- [x] Enlarged Atelier Rack jars, names, and tap targets in a two-column layout that adapts to narrow windows.
- [x] Redraw all six brush profiles and the built-in and custom jars. Show the active tool and layer at a glance and keep brush paint colour paired with a separate load meter.
- [x] Correct the extra sRGB conversion in the desktop canvas and atlas previews so the displayed paint and PNG export use the same colour values.
- [x] Integrated asynchronous procedural Win32 audio feedback (drawer slides, jar seating clacks, brass latch toggles).
- [x] Implemented 8-channel physical Kubelka-Munk spectral curves for Genuine Vermilion / Cadmium Red (PR106/PR108) and Bone Black / Genuine Sepia (PBk9/Melanin).
- [x] Eliminated rack jar pale pastel wash by rendering authentic crisp pigment silhouettes with glass borders.
- [x] Dedicated fluid ink simulation to independent `ink_canvas` buffer with undo history snapshotting, freeing all 8 atlas floats for 100% pure oil pigment mass conservation.
- [x] Phase 1: Implement closed-form finite-thickness Kubelka-Munk film equations across 31 spectral bands in WGSL and CPU colorimetry.
- [x] Phase 1: Implement Saunderson surface boundary optics (k2=0.60) modeling linseed oil internal reflection and diffuse body reflectance.
- [x] Phase 1: Eliminate chalky pastel wash on canvas strokes, achieving pure saturated Cadmium Red [253, 0, 0], Vermilion [254, 10, 0], Rose Madder [253, 55, 16], and Dragon's Blood [246, 53, 0].
- [x] Phase 1: Verify 120 Hz benchmark passes with 2.10 ms p95 frame latency (470+ FPS) on Direct3D 12.
- [x] Phase 2: Implement dedicated `dry_canvas` GPU storage buffer (32 MB) and `Command::DryCanvas` (mode 14) to lock wet canvas paint into an immovable dry substrate while keeping the palette wet.
- [x] Phase 2: Implement two-layer finite-thickness Kubelka-Munk substrate transfer optics ($D = (R_{\infty,\text{wet}} - R_{\text{sub}}) / (1 - R_{\text{sub}} R_{\infty,\text{wet}})$) in WGSL display shaders and CPU colorimetry.
- [x] Phase 2: Calibrate Titanium White scattering ($S \in [18, 28]$) for physical hiding power when painting opaque clouds over dark dried underpaintings.
- [x] Phase 2: Add "☀️ Dry canvas" UI button, `Ctrl+D` shortcut, tactile brass audio feedback, and full 8-level undo/redo support.
- [x] Phase 2: Verify layer separation, non-bleed overpainting, and undo restoration with hardware DX12 unit tests and 120 Hz benchmark (p95 11.16 ms).
- [x] Step 1: Implement Pinned Notes & GPU Diagnostic Inspection system (`src/notes.rs`, `notes.json`).
- [x] Step 1: Add Note Tool (`N` key) with canvas pin badges (`①`, `②`, `✓`) and interactive egui popovers.
- [x] Step 1: Implement direct GPU diagnostic sampling (`PaintGpu::sample_diagnostics`) capturing wet/dry 8-channel pigment masses, bristle loads, rendered sRGB, and intimate mixture optical comparison.
- [x] Step 1: Add quick F12 diagnostic dump and CLI inspection commands (`--notes`, `--note-done <id>`, `--inspect-pixel <x> <y>`, `--clear-done-notes`).
- [x] Step 1: Fix Note popover text focus by guarding shortcut triggers with `!ctx.wants_keyboard_input()`, wrapping popup in `egui::Window` with stable ID, and preventing outside canvas clicks from discarding composed note text.
- [x] Step 1: Implement Notes Manager (`📋 Notes (open/total) ▾`) toolbar window for viewing note lists, toggling status, 1-click panning to pins, inspecting GPU layer diagnostics, and deleting notes.
- [x] Phase 2.1: Fix multi-layer drying optical collapse: implement 16-bit packed spectral substrate reflectance buffer (`dry_substrate`, 64 MB) and Kubelka 1954 optical strata transfer in WGSL compute shaders.
- [x] Phase 2.1: Eliminate muddy darkening and color shifts on repeated drying, enabling infinite glaze stratification (e.g. Cadmium Red + Hansa Yellow over Phthalo Blue) with bit-for-bit optical fidelity and 1.96 ms p95 120 Hz latency (510+ FPS).
- [x] Phase 2.2: Implement "Fill Jar" from the main canvas as well as the palette, capturing combined wet (`canvas`) and cured dry (`dry_canvas`) pigment recipes into custom jars with 100% reproduction fidelity.
- [x] Phase 2.2: Calibrate diagnostic optical opacity calculation (`top_layer_opacity_pct`) to true ASTM D2805 physical contrast ratio ($R_0 / R_\infty$), accurately differentiating transparent glazes (Quinacridone Magenta) from opaque mass tones (Titanium White, Cadmium Red).
- [x] Phase 2.3: Calibrate multi-coat layer accumulation & mass tone coverage for Phthalo Blue (PB15) and Quinacridone Magenta (PR122). Replaced artificial asymptotic $R_\infty$ saturation ceiling with realistic low-scattering, high-absorption spectral anchors ($S \in [0.10, 0.25]$, $K_{\text{red}} \ge 30.0$). Glazes remain luminous and transparent at low thickness ($X < 0.5$) over white gesso, while multiple dried coats ($X \ge 1.5$) build authentic opaque mass tone (midnight navy [0, 52, 120] and deep ruby-carmine [129, 0, 78]). Verified with automated multi-coat hardware test suite and 7.81 ms p95 120 Hz benchmark.
- [x] Phase 3: 3D Impasto Relief & Studio Lighting. Real-time physical paint thickness and height tracking (wet + dry pigment mass), procedural primed linen canvas weave texture ($H_{\text{weave}}$), central-difference surface normal gradient computation, classical studio raking directional light (315° NW, 45° elevation), and wet-vs-satin Blinn-Phong specular bristle sheen ($F_0=0.04$). Applied strictly to the canvas while keeping the palette flat optical colorimetry. Interactive workbench controls under brush maintenance (Impasto Depth, Canvas Weave, Bristle Sheen, Azimuth, Elevation, Reset to North Light). Verified with 11 Direct3D 12 hardware tests and 1.53 ms p95 120 Hz benchmark (650+ FPS).
- [x] Fix pen release, hover tracking, and event loop backlog unresponsiveness: enforce `POINTER_FLAG_INCONTACT` and `POINTER_FLAG_UP` in Win32 pointer subclassing (`src/pen.rs`), clamp micro-dab spacing to $\ge 0.75\text{ px}$ and reject zero-pressure samples in stroke interpolator (`src/stroke.rs`), terminate zero-pressure strokes in `move_stroke` (`src/main.rs`), post `WM_NULL` on pointer events to wake winit with zero latency, and include active strokes and pending commands in event loop polling so command queues never starve. Verified with 11 DX12 unit tests and 4.99 ms p95 120 Hz benchmark.
- [x] End pen strokes at the last contact sample and let light contact start painting when pressure arrives. Apply pending rack clicks before the next pen stroke so rapid color changes preserve input order.
- [ ] Validate pen tablet drawing and pressure curves at 100% and 150% Windows DPI scaling, including rapid jar-to-canvas taps and lifting while moving the pen.
- [ ] Verify flat brush mark consistency between 0° and 90° across physical tablet strokes.
- [ ] Confirm wipe rag swipe gesture (-10% load) and Clean brush responsiveness on tablet.

## Upcoming feature preparation (ready for implementation)

- [x] Phthalo Blue calibration phase 1. Capture and reproduce the [Studio Essentials PB15 baseline](calibration/phthalo-blue/README.md) with lit and unlit swatches, center sRGB samples, spectral anchors, and a 120 Hz benchmark.
- [x] Phthalo Blue calibration phase 2. Apply studio lighting in linear RGB, report same-film black/white luminance hiding, and check the canvas and white-matched PNG alpha over multiple grounds.
- [x] Limit the built-in workbench rack to Studio Essentials during calibration and retain legacy pigment slots for replay.
- [x] Palette knife tool for crisp scraping, blending, and applying thick opaque patches.
- [x] Interpolate palette knife turns, soften the overlap between steered knife dabs, record desktop Auto-follow for replay, and expose blade angles per sample.
- [x] Sweep the moving palette knife between samples, with distance-based transfer and DX12 checks for paint-height uniformity and wet pigment conservation.
- [ ] Validate palette knife placement, turning, and lift on a physical pen tablet at 100% and 150% Windows DPI scaling.
- [x] Robust oil brush pack (Hog-Bristle Flat, Filbert, Fan, Palette Knife, Soft Mop, Dry-brush skip, and Auto-follow stroke rotation).
- [x] Add split jar dips and swept hog-bristle flat contact with pressure-dependent bundle breakup.
- [ ] Validate flat-brush split loading, pressure, and lift with a physical tablet at 100% and 150% Windows DPI scaling.
- [x] Give Round a finer light-pressure tip and continuous paint transfer through pressure ramps.
- [ ] Validate Round touchdown, broad strokes, and lift with a physical tablet at 100% and 150% Windows DPI scaling.
- [x] Sweep Filbert contact through turns, with soft oval edges and pressure-dependent bristle texture.
- [ ] Validate Filbert rolls and lift with a physical tablet at 100% and 150% Windows DPI scaling.
- [x] Sweep Fan contact through turns and let pressure bring its separated tufts together.
- [ ] Validate Fan tuft separation, firm-pressure overlap, and lift with a physical tablet at 100% and 150% Windows DPI scaling.
- [ ] Additional pigments / customizable palette slots (e.g. Raw Umber, Cadmium Red, Viridian).
- [x] Project persistence / session save-and-load (saving canvas, palette state, and swatches to disk).

## Community feedback roadmap (Discord)

### Phase A — Game-Asset Exports
- [x] Transparent PNG export: map paint coverage / ASTM D2805 opacity to alpha channel without white gesso background.
- [x] Height & Normal map export: export Phase 3 Impasto thickness buffer and central-difference surface normals as PNGs.
- [x] Palette export: export custom jar recipes (pigment weights + sRGB preview) to JSON / `.gpl`.

### Phase B — Texture & Underpainting Workflow
- [x] Seamless tiling / wraparound mode: toroidal coordinate wrapping in brush/dab stamping and Phase 3 normal gradient sampling.
- [x] Import image as dried underlayer: uplift sRGB image into `dry_substrate` so wet paint can glaze and layer over sketches or external renders.
- [x] 3-Layer Studio Stack (Reference → Sketch → Paint): non-destructive Reference Layer (`Import Reference…`, `👁 Ref` toggle, opacity), Charcoal Pencil & Eraser on a dedicated Sketch Layer with linen tooth grain, and a `🗂 Layers` panel in the workbench dock.

### Phase C — Stroke Recording, Headless CLI & Deep Undo
- [x] Stroke recording, replay & headless CLI rendering: JSON stroke/command schema for deterministic replay, AI/agent control, and headless PNG export.
- [x] Deeper undo: expand beyond 8 steps via compressed/CPU-offloaded snapshots or checkpoints + JSON stroke replay.

### Phase D — Standalone Pigment Engine Crate
- [x] Extract core Kubelka-Munk spectral math and WGSL mixing shaders into a standalone workspace crate under `MIT`, keeping the desktop app `GPL-3.0-only`.

### Phase E — Reachable Underlayer, Batch Animation & Agent Docs
- [x] Reachable underlayer import: expose `ImportUnderlayer` in `File → Import Dried Underlayer…`, support `underlayer_path` in `pigment-studio-recording-v1` JSON, and add `--underlayer <img.png>` to the `--render` CLI (keeping `ImportUnderlayer` active in non-test builds) for headless glazing over 3D renders.
- [x] Deterministic batch rendering: add `--batch <manifest.json>` (or multi-frame CLI) reusing one DX12 `PaintGpu` instance across many recordings or per-frame underlayer PNGs with deterministic reset (`Command::Initialize`) between frames.
- [x] Documented recording format: publish a formal JSON Schema for `pigment-studio-recording-v1` plus a reference table of `tube` indices (`0..7`), `dip_rack` cabinet slots (`0..19`), and brush profiles so agents can author strokes from scratch.

- [x] Remove the separately rendered brush circle so the native canvas crosshair follows mouse and Windows pen cursor directly.
- Cursor removal verified with formatting, 10 sequential DX12 tests, and the 120 Hz benchmark (p95 2.33 ms). Initial parallel suite had GPU memory exhaustion; pen hover and lift tests passed. Hands-on mouse and stylus checks at 100% and 150% DPI remain.
- [x] Native hover dot with light center and dark rim, hidden during painting. User verified mouse/stylus behavior.

## Undo reliability phase 1
- [x] Bound desktop undo bookkeeping and available-step labels to the GPU canvas history capacity (8/4/2 snapshots).
- [x] Reset CPU/GPU undo history, queued input, replay commands and recording on New Canvas and resizing. Opening a project starts a fresh undo history.
- [x] Clear pen contact before undo and gate painting during queued restoration. Remove synchronous deep replay from ordinary desktop undo.
- [ ] User validation on square, wide, tall and 4K canvases with mouse and stylus at 100%/150% DPI. Phase 2 waits for this check.
- Validation: 3 pen-contact tests, 5 undo-focused tests and 11 sequential DX12 tests passed. Release benchmark p95 2.36 ms over 1,200 samples at 120 Hz. Mouse/stylus and display scaling validation awaits the user.

## Pen hover streak investigation
- [x] Latch promoted pen mouse-event routing at press, including canvas presses arriving before native pen delivery. Widget presses retain their release when crossing onto canvas.
- [x] Require contact in both the pointer-down message and pen record.
- [x] Add opt-in bounded input trace (PIGMENT_INPUT_TRACE), saved to the Windows temp folder with F12 or on app exit. Includes native contact/pressure, promoted mouse routing and active stroke source.
- [ ] User verification of hover, lift, rapid jar taps and undo with the physical tablet.
- Pen-routing validation: all 6 pen tests and 11 sequential DX12 tests passed. Release 120 Hz benchmark p95 2.67 ms. Physical tablet hover/lift and 100%/150% DPI checks remain pending.

## Captured hover pressure and note placement
- [x] Use a 16/1024 start and 8/1024 release dead zone for native pen pressure. Captured hover was falsely flagged as contact with pressure 1–8/1024.
- [x] Map note pins, popovers and pan-to-note using actual canvas width and height rather than a fixed 1024 scale.
- [ ] Physical tablet verification of hover suppression and very light strokes. These thresholds intentionally reject the lowest pressure values.
- Residual-pressure validation: 7 pen tests and 11 sequential DX12 tests passed. Release benchmark p95 2.02 ms. Reopened with tracing for physical tablet verification.

## Native pen taps on controls
- [x] Route native pen contacts outside paint surfaces directly to egui pointer press/move/release, using the current Windows display scale.
- [x] Apply residual-pressure filtering to control taps, cancel incomplete gestures, and suppress duplicate promoted mouse delivery when native input owns the gesture.
- [x] Defer samples following a UI release until layout applies the selected control before painting.
- [ ] User validation of brush selection, Clean Brush, jars, menus, drag controls and text entry at 100%/150% DPI.
- Native UI validation: 9 pen tests and 11 sequential DX12 tests passed. Release 120 Hz benchmark p95 2.33 ms. Reopened with input tracing for physical control-tap verification.

## Rack scrolling and diagnostic feedback
- [x] Disable content drag/momentum scrolling in the Atelier Rack, matching the tools scroll area. Wheel and scrollbar scrolling remain available.
- [x] Show input trace save success/failure in the top toolbar area so F12 feedback is visible regardless of workbench scroll position.
- [ ] User verification of pigment taps and scrollbar behavior with the physical pen.
- Rack feedback validation: formatting, 9 pen tests and focused DX12 undo-history test passed. Release benchmark p95 1.81 ms at 120 Hz. Physical pen rack-scroll check pending.

## Auto Flow
- [x] Add an independent Auto Flow checkbox and supply swatch to each oil brush card, default off.
- [x] Replenish the remembered supply on the GPU while retaining wet pickup and keeping reservoir capacity bounded. Clean Brush primes the remembered supply.
- [x] Preserve toggles and supply in undo/project state, upgrade earlier project payloads with Auto Flow off, and expose recording/serve events and brush-state inspection.
- [ ] User verification of continuous painting, contamination, clean, brush switching, pen targets and 100%/150% DPI.
- Auto Flow validation: all 13 DX12 tests, custom-feed project save/reopen, older-project compatibility and workspace checks passed. CLI retained full blue supply after 160 long Flat strokes. Release 120 Hz benchmark p95 2.76 ms.
- Desktop UI verified checkbox clicks, supply swatches, independent Round/Flat loads and undo of supply/toggle. Clear stale supply prompts on dip and undo. Physical stylus and DPI checks remain for user validation.

## Desktop undo storage, phase 2
- [x] Save changed row bands on first write, with separate brush state and wet ink timing.
- [x] Cover repeated undo and wrapped, overlapping strokes on square, wide, tall and 4K canvases in the DX12 regression.
- Validation: 15 DX12 tests passed. The focused undo regression passed again after limiting redraws to restored rows. The release benchmark reported 4.63 ms p95 with 1,174 paint frames from 1,200 samples. Physical pen and 100%/150% DPI checks remain.

## Wet brush comparisons, phase 1

- [x] Add a headless comparison command that starts each candidate from the same recorded wet paint and exports matched crop PNGs.
- [x] Bundle soft transition, hard edge, and curved stroke examples with clean Soft Mop and one-dip Filbert passes.
- [x] Add a DX12 regression for candidate isolation, repeatability, crop dimensions, and base recording preservation.
- Validation: three focused DX12 tests passed. The CLI produced nine crops, matched the standard color export pixel for pixel in the controls, and protected existing outputs. The release 120 Hz benchmark measured 1.62 ms p95.

## Directional Soft Mop, phase 2

- [x] Add an opt-in recording field for a swept, path-aligned Soft Mop footprint.
- [x] Add a matched directional pass to the wet comparison board and check the affected area, pigment conservation, and sample-rate sensitivity on DX12.
- Validation: three focused DX12 tests passed. The curved pass affected 2,675 pixels versus 5,239 for the round Mop. Quadrupling the samples changed 0.19% of the measured pigment movement. All nine Phase 1 crops remained byte-identical. Initial desktop benchmark runs varied from 16.41 to 56.23 ms p95. The back-to-back 120 Hz check measured 2.82 ms for the previous commit and 3.59 ms with the prototype, each presenting 1,199 of 1,200 inputs.

## Wet paint transfer, phase 3

- [x] Add opt-in per-stroke Pickup and Laydown multipliers to oil recording replay.
- [x] Compare clean seam softening and a preloaded color-carry pass on the wet board.
- [x] Cover independent transfer, conservation, and explicit neutral defaults with a DX12 regression.
- Validation: three focused DX12 tests passed. All 12 Phase 2 comparison crops stayed byte-identical, out-of-range settings were rejected, and the 120 Hz desktop benchmark measured 4.81 ms p95.

## Agent-native painting CLI

- [x] Add GPU-free help and machine-readable capabilities to the standalone executable.
- [x] Bundle a runnable physical pigment mixture and pressure-shaped stroke with a PNG and replayable recording as outputs.
- [x] Embed traditional portrait guidance and expose readable and JSON workflow discovery.
- [x] Add thumbnail and crop capture and palette inspection to the agent session.
- [x] Run the full portrait workflow from a reference folder using the visual feedback tools.
- Portrait registry validation: a standalone copy listed and described the workflow in text and JSON. The existing DX12 renderer exported the monochrome checkpoint and a revised eye-shadow pass. The CLI protocol and directional Mop tests passed. The 120 Hz benchmark measured 5.18 ms p95.
- Visual feedback validation: the DX12 capture and existing serve regression tests passed. Replaying the portrait checkpoint produced a 256 px overview and pixel-identical native crops. The palette sample matched the displayed PNG pixel and returned wet masses. The 120 Hz benchmark measured 5.02 ms p95.
- Standalone portrait acceptance: Codex drove a copied executable from a fresh reference folder. The run reviewed and revised a monochrome underpainting, sampled four wet mixes, and refined the eye area from a native crop. Studio reopened the finished project with its palette. Fresh headless replay matched the saved color PNG pixel for pixel. The DX12 visual feedback test passed and the 120 Hz benchmark measured 7.41 ms p95.
- Validation: the executable ran outside the repository with no companion files. Its embedded schema validated the quickstart recording, and its documented serve requests produced a pixel-identical DX12 PNG. The CLI unit test and focused DX12 Soft Mop test passed. The release 120 Hz benchmark measured 7.05 ms p95.

## Agent live painting, phase 3

- [x] Add named undoable paint batches, expected revisions, and retry receipts to the standalone serve session.
- Batch validation: focused DX12 batch and legacy serve regressions passed. The published requests verified retry and Undo outside the repository, and legacy resize followed by native export still worked. The 120 Hz benchmark measured 2.80 ms p95 on rerun after a 21.10 ms run exceeded the target.
- [x] Attach an outside agent to a user-selected open workbench canvas.
- Attachment validation: a separate CLI process used the copied Windows command to paint a named pass, retry it without repainting, and reject a stale revision. Disconnect returned the brush to the user and one desktop Undo restored the blank canvas and empty brush. Protocol and focused DX12 tests passed. Release 120 Hz benchmark p95 was 2.65 ms.
- [x] Add pause, resume, and cancellation to live workbench attachment.
- [x] Add revision-tagged live canvas thumbnails and native crops through the attachment CLI.
- [x] Open native projects and PNG references in separate workbench windows from the CLI.
- CLI open validation: relative paths containing spaces opened the editable project and PNG reference in separate windows outside the repository. Invalid inputs exited with an error. The focused DX12 project and reference tests passed, and the 120 Hz benchmark measured 13.62 ms p95.
- Live capture validation: a separate CLI captured the canvas before and after painting, verified a native crop pixel for pixel against the full capture, and rejected out-of-bounds requests. The attachment and DX12 visual feedback tests and the 120 Hz benchmark passed.
- Live verification: a paused CLI batch was rejected at revision 0 and committed after resume. Cancel between passes revoked the connection and preserved the completed pass. A mouse stroke after handoff and the agent pass each undid separately. Protocol and DX12 batch tests passed. The 120 Hz benchmark measured 2.90 ms p95.

## Optional agent chat, phase 4

- [x] Prove the Codex App Server adapter with a synthetic reference, streamed activity, one named DX12 paint pass, and visual review in a follow-up turn.
- [x] Add the Studio chat panel and connect it to an attached workbench.
- Workbench validation: pasted a prompt into the panel with a synthetic PNG opened from the CLI. Codex streamed activity, committed a named live pass, displayed and reviewed the captured thumbnail, and handed the brush back. A single desktop Undo restored the canvas and empty brush. Attachment and focused DX12 batch tests passed. The 120 Hz benchmark measured 3.99 ms p95 on the initial panel build.
- [ ] Evaluate an Antigravity adapter when requested.
- Adapter validation: signed-in Codex App Server accepted the reference, committed six brushstrokes, and used the captured PNG to compare an edge with the reference. The native project and replay were verified. A separate turn emitted the interrupted status on cancellation. The 120 Hz benchmark measured 14.43 ms p95.

## v0.3.2–v0.3.3 — 4K UHD, Swept Brushes, Pollock Splatter & Pen-Lift Polish

- [x] Custom canvas dimensions (`128 × 128` to `4096 × 4096`, 4K UHD `3840 × 2160`), adaptive undo history, and `--benchmark-size WxH`.
- [x] GPU Paint Gravity & Viscosity simulation with 6 viscosity presets and coalesced `gravity_step` recording (`v3`).
- [x] Jackson Pollock Splatter / Sling tool with 5 one-click presets (*Pollock Whip*, *Fine Mist*, *Heavy Enamel*, *Dry Flick*, *Matrix Plow*) and inline Gravity Drip toggle.
- [x] Swept-capsule optimization across all 6 brushes (including Soft Mop) running at 284–450 FPS (`p95 <= 3.52 ms`) at 4K UHD on Radeon RX 5700 XT.
- [x] Live diagnostic **⚡ FPS** viewport HUD with active Splatter preset & Gravity readout, `[` / `]` brush size hotkeys (`4..=300 px` oil, `4..=128 px` splatter), and dual-contrast cursor ring.
- [x] `File → Open Demo` submenu with both `Studio Essentials Mixing Matrix (1024×1024)` and `4K UHD Mixing Matrix (3840×2160)`.
- [x] Pen-lift puddle fix (enable Soft Mop sweep in `start_stroke`, ignore stationary pressure drops on lift-off) and multi-resolution `--serve` / `--batch` / `v3` `legacy_sweep` compatibility fixes.

## Paint-carried sheen

Paint stores mass-weighted reflection strength and roughness alongside its eight pigment masses. Loading, pickup, deposition, custom jars, Auto Flow, gravity, drying and undo carry these values with the same transfer operations. Catalog edits change future dips; existing paint keeps its material. Wet and dry paint display the same chosen sheen; Dry only locks transfer. Native saves use PIGMENT3 and require fresh saves; older project layouts are rejected.

Validation: DX12 material loading/mixing, wipe/undo, deposition/drying, custom jars/Auto Flow and fresh save round trip passed. DX12 oil workbench conservation passed. Release neural gloss benchmark: 3.97 ms p95, 1191 frames from 1200 inputs. Manual tablet and DPI checks remain.


Brush load indicators now asynchronously read the GPU reservoirs after paint commands; percentages and progress bars no longer rely solely on estimated depletion. Corrected agent meter decoding to the 48-byte material layout. DX12 sheen transfer and all-brush Auto Flow tests passed. Manual tablet/DPI validation remains.

Meter reads are limited to 10 Hz with one pending readback. Final neural gloss 120 Hz benchmark passed at 12.45 ms p95, 1061 frames from 1200 inputs. The initial per-frame readback missed the latency target and was replaced.


Added broad studio reflection for extreme canvas tilts. DX12 checks gloss at both 45-degree axes and combined tilt in both lighting modes and verifies unchanged paint state. The angle sweep now checks a distinct peak without requiring the old directional-only contrast ratio.
Validation: extreme-tilt DX12 and wet/dry angle sweep passed. Neural gloss 120 Hz benchmark passed at 2.92 ms p95, 1199 frames from 1200 inputs. Interactive tilt and tablet/DPI review remain manual.

Diagnostic note 1 at tilt -24/-45 exposed excessive roughness attenuation in the broad room reflection. Replaced the squared roughness visibility factor with a mild energy attenuation; the extreme-angle regression now exercises satin with the reported light direction and tilt. Manual visual review remains required.
Validation: satin extreme-angle DX12 check passed in both lighting modes. Release neural gloss benchmark: 3.17 ms p95, 1199/1200 frames. Note remains open for artist visual review.

High-gloss diagnostic follow-up: notes now include actual mass-normalized wet/dry, brush and Auto Flow sheen values read from GPU material storage. DX12 transfer test validates captured values against a known mixed finish. The artist's note remains unresolved pending actual stroke material evidence; no additional lighting adjustment was made.
Diagnostic build benchmark passed at 4.60 ms p95, 1198/1200 frames.

High-gloss note LIwBwu reproduction uses captured mass, material, tilt and light. New DX12 acceptance requires a bright shaped reflection across the surface, rather than merely nonzero specular energy. Manual tablet/DPI and visual acceptance remain pending.
Validation: captured high-gloss reproduction passed with a 62–227 sRGB range and smooth reflected panel; wet/dry angle sweep passed with matching appearance at every sampled angle. Final release benchmark passed at 4.27 ms p95, 1192/1200 frames.

Cardinal-angle sheen follow-up: added side-wall and ceiling/floor softboxes to fill gaps left by the corner-favoring light layout. DX12 high-gloss regression now covers all four straight 45-degree tilts, a diagonal, and note Cg6yej's -6/-45 tilt; every case meets brightness and reflection-shape checks. Manual visual/tablet/DPI acceptance remains pending.
Release neural gloss benchmark passed: 4.43 ms p95, 1193 presented frames from 1200 inputs.

## Coherent studio environment upgrade

- [x] Replace angular panel masks with a complete fixed studio environment and six GGX-prefiltered roughness levels.
- [x] Use consistent perspective rays and a shared GGX material response in both lighting modes.
- [x] Add Reflection only under Studio Light and record it in diagnostic captures.
- [x] Validate small matte/satin/high-gloss strokes across the full tilt grid, inspect the resulting contact sheet, and run DX12 material/drying regressions and the 120 Hz benchmark.
- Manual tablet and Windows DPI validation remain pending.

Environment validation: the 147-case DX12 sweep passed and its contact sheet was inspected. Mean reflection-only red-channel display values across the grid were 34.52 (matte), 66.03 (satin), and 89.81 (high gloss); these are diagnostic display values, not measured gloss units. Material transfer/save tests, wet/dry angle sweep and explicit high-gloss weave regression passed. The release neural-gloss 120 Hz benchmark passed at 7.44 ms p95 with 1117 frames from 1200 inputs.

## Agent painting and sheen study

- [x] Paint Chromatic Orbit through the public JSON-line agent API with varied colors, catalog finishes, wet blending, knife marks, Auto Flow and a harvested custom jar. Save the PNG, replay recording, and native project under `artifacts/chromatic-orbit`.
- [x] Verify exact PNG restoration after Undo, idempotent batch retry, preserved custom-jar material values in the native export, and pixel-identical replay in a fresh process.
- Follow-up candidates are documented in `artifacts/chromatic-orbit/tool-audit.json`: explicit material controls, sheen-aware inspection, view/sweep rendering, catalog/override discovery and self-contained material recording. A malformed `set_mix` sheen field was silently ignored in an isolated probe.
- Renderer follow-up: the study's opaque high-gloss gold coat stores [1.0,0.16], but averaging it with buried dry ground produces [0.5910,0.4370]. Define surface-aware finish composition separately from conservation of physically mixed wet paint.

## Material-aware agent mixing/loading

- [x] Add preset/numeric material selection to set_mix and dip/load events, with canonical numeric recordings.
- [x] Keep overrides local to incoming paint, including Flat lanes, custom jars and Auto Flow supply. Freeze desktop rack-dip material in recordings.
- [x] Advertise material controls in capabilities, recording schema and the Codex paint-pass adapter. Reject unknown/invalid material inputs.
- [x] Complete public-CLI smoke checks and the DX12/120 Hz validation before handing back the release.

Validation: material preset/input and DX12 loading/mixing/replay tests passed, as did the DX12 oil workbench. Public CLI checks confirmed numeric recording values, expected mixed material, rejected invalid requests without revision changes, and pixel-identical fresh replay. Release neural-gloss 120 Hz benchmark: 13.92 ms p95, 1013 presented frames from 1200 inputs. Interactive tablet and Windows display scaling checks remain pending.

## Agent sheen inspection

- [x] Expose the wet, dry, and combined surface profiles, individual brush lanes, saved Auto Flow supply, and custom jar materials through the agent API.
- [x] Verify DX12 material tests and public API inspection of wet and dried paint, split lanes, saved supply, custom jars, empty samples, and revision stability. The release neural-gloss 120 Hz benchmark measured 2.63 ms p95 with 1198 frames from 1200 samples. Interactive tablet and Windows scaling checks remain pending.

## Visible surface finish

- [x] Use wet film hiding to compose the finish over dried paint and preserve the resolved finish when drying.
- [x] Verify opaque gloss over matte and matte over gloss, thin glazes, dry conservation, specular map stability, and existing material mixing/replay on DX12.
- Release 120 Hz neural-gloss benchmark: 2.62 ms p95, 1198 frames from 1200 samples. Interactive tablet and Windows scaling checks remain pending.
- [x] Verify all three layered finishes across nine tilt angles using the agent inspection fields and rendered frames. Wet mass transferred into the dry layer, and drying changed no tested lit or reflection channel by more than one 8-bit code value.

## Agent reflection comparison

- [x] Add a headless tilt sweep that exports aligned lit and reflection-only views and reports regional reflection luma for each angle.
- [x] Verify on DX12 that repeated angles produce identical images, invalid angles create no output, and the sweep preserves the original canvas capture and session revision.
- Release 120 Hz neural-gloss benchmark measured 9.59 ms p95 and presented 1180 frames from 1200 samples. Interactive tablet and Windows scaling checks remain pending.

## Interactive painting export

- [x] Add **File → Export → Interactive Painting (HTML)** with embedded material maps, viewer runtime, saved tilt and light direction.
- [x] Verify the DX12 export preserves the displayed canvas and packages all four maps. Open the generated HTML from disk in Edge with networking disabled and check tilt, reset, reflection-only mode, and the narrow viewport layout.
- Release 120 Hz neural-gloss benchmark measured 1.58 ms p95 with 1198 presented frames from 1200 samples. Hands-on tablet and display scaling checks remain pending.

## Animated tilt GIF export

- [x] Add a 24-frame loop with size and reflection-only controls. Use one palette per animation to stabilize colors across frames.
- [x] Verify both After the Rain loops on DX12, including frame count and timing, unchanged Studio output, and visible changes between angles.
- Release 120 Hz neural-gloss benchmark for the display shader change measured 1.90 ms p95 with 1198 presented frames from 1200 samples. Hands-on tablet and Windows scaling checks remain pending.

- [x] Replace the fast GIF motion with a single eased corner-to-corner path. The 48-frame loop takes 9.6 seconds and reverses only at the two opposite tilt corners.

## Recent paintings

- [x] Remember successfully opened and saved native projects in the File menu, up to ten unique paths per Windows user.
- [x] Verify ordering, deduplication, persistence, clearing, and recovery from invalid preference data.
- DX12 project replay and export regression passed. The 120 Hz benchmark missed on the first run (25.40 ms p95) and passed on the same build on rerun (3.64 ms p95, 1188 frames). Hands-on menu, tablet and display scaling checks remain pending.

## Unsaved painting protection

- [x] Route painting replacement and exit through a shared Save / Discard / Cancel prompt. Defer the action until a requested save succeeds.
- [x] Display the project filename and unsaved marker in the title bar. Verify that an older completed save cannot clear later edits.
- DX12 native project round trip passed. The 120 Hz benchmark measured 6.66 ms p95 with 1060 frames from 1200 samples. Windows dialog, tablet, and display scaling click-through checks remain pending.

## Project view persistence

- [x] Store tilt and Neural Gloss in native project lighting metadata, restore both on open, and mark view changes as unsaved.
- [x] Verify pixel-identical DX12 native project round trips with Neural Gloss enabled and disabled. Older project metadata opens flat with the desktop launch default for Neural Gloss.
- Headless lighting replay and unsaved marker tests passed. The 120 Hz benchmark measured 8.42 ms p95 with 1165 frames from 1200 samples. Hands-on tablet and display scaling checks remain pending.

## New Painting menu

- [x] Put presets and custom dimensions under **File → New Painting…**. Choosing a size is reversible until **Create Blank Painting**, which uses the shared unsaved-work prompt.
- DX12 project round trip passed. The 120 Hz benchmark measured 6.46 ms p95 with 1143 frames from 1200 samples. Hands-on menu, tablet, and display scaling checks remain pending.

## File export groups

- [x] Group artwork formats under **Share Painting** and maps, texture sets, and custom jar palettes under **Export Assets**.
- [x] Suggest project-based names in desktop export dialogs. Texture set stems use underscores for characters outside the engine-safe filename set.
- DX12 HTML and texture-set exports passed. The 120 Hz benchmark measured 15.31 ms p95. Hands-on menu and filename dialog checks remain pending.

## Recording label and 4K demo

- [x] Label the append action **Apply Recording to Current Painting…** and compile strokes for the current canvas dimensions.
- [x] Bundle the original 4K matrix recording and regenerate a compatible PIGMENT3 copy. Keep the legacy local copy as a backup.
- [x] Replace the native unsaved confirmation with an in-window dialog so it does not depend on a separate Windows dialog.
- Bundled replay compilation and DX12 demo regression passed. The regenerated 4K file passed native header and payload validation. The 120 Hz benchmark measured 5.23 ms p95. The Windows UI verifier could not initialize, so the new modal click-through, tablet, and scaling checks remain pending.

## Subtle GIF motion

- [x] Reduce diagonal travel from 90 to 9 degrees per axis around the current view, keeping the full sweep inside the tilt limits. Preserve the painting's lighting and 9.6-second loop.
- DX12 GIF regression passed. Both After the Rain exports contain 48 frames. The 120 Hz neural gloss benchmark measured 2.06 ms p95. Hands-on tablet and display scaling checks remain pending.

## Moving light

- [x] Add a Light pad below Canvas tilt and a fixed-view Move light GIF option with a ±30° directional sweep.
- DX12 passed for both motions in lit and reflection-only views. The 120 Hz benchmark measured 2.46 ms p95. Interactive pad, tablet and display scaling checks remain pending.

## Orbit light

- [x] Add a clockwise 16-second orbit at 72° elevation, with a fixed canvas and enlarged animated Light pad preview.
- DX12 GIF regression passed for all three motions and both views. The 120 Hz benchmark measured 1.84 ms p95. Interactive preview, tablet and display scaling checks remain pending.

## Adjustable GIF preview

- [x] Preview the rendered painting before palette reduction. Add play, pause, frame scrubbing, timing, direction, motion range and reset controls. Tighten the default orbit from 18° to 8° off vertical.
- DX12 passed all three modes and a custom orbit frame comparison. The preview matched the unquantized export pixels. The 120 Hz benchmark varied from 5.31 to 16.09 ms p95 across two runs, both inside the 16.7 ms target. Hands-on slider, tablet and scaling checks remain pending.

## Floating controls and paint input

- [x] Exclude visible windows and dropdowns from mouse and pen painting. Reserve outside presses for dismissing open menus.
- 12 targeted tests passed including scaled hit regions, pen routing, tilted coordinates and DX12 GIF preview. The 120 Hz benchmark measured 3.37 ms p95. Hands-on mouse, tablet and mixed-DPI checks remain pending.

## Metallic optics phase 1

- [x] Add a temporary gold and silver surface preview using 31-band conductor Fresnel tables. Metallic transport and flake orientation remain future work.
- CPU optical limits and DX12 tilt, albedo and redraw checks passed. Standard neural gloss benchmark at 120 Hz measured 4.95 ms p95. Hands-on UI, pen and scaling checks remain pending.

## Metallic paint phase 2

- [x] Load and mix gold and silver through normal brush services, Flat lanes, custom jars, Auto Flow and recordings. Resolve the visible metallic finish on drying.
- DX12 metal preview, transport and ordinary sheen tests passed. The 120 Hz benchmark measured 4.26 ms p95. Manual Windows UI, pen and display scaling checks remain pending.

## Metallic flakes phase 3

- [x] Add stable procedural microfacets aligned with brush travel, retaining independent wet and dry directions in the unused half-word after spectral band 31.
- Four DX12 metallic tests passed including orientation, undo, drying, native reload and crossed-stroke GIF export. Hands-on pen and display scaling checks remain pending.

## Neural metallic flakes phase 4

- [x] Train a 16-unit network on simulated brushed facets and blend its direct reflection estimate into oriented metallic paint under Neural Gloss. Held-out mean absolute error was 0.0084 across 5,000 simulated cases.
- Four DX12 metallic tests passed, including comparison with Neural Gloss disabled and unchanged albedo. Interactive pen and display scaling checks remain manual.

## Iridescent mica preview phase 1

- [x] Train a `4 → 24 → 24 → 3` thin-film interference network (`calibration/train_mica.py`) against 31-band Airy optics (`0.0090` held-out MAE, `0.0258` p95 across 5,000 cases) and add a **Mica** preview mode with a `70–220 nm` film thickness slider under **Metal preview**.
- All five DX12 metallic/mica tests passed on the RX 5700 XT, and the 120 Hz release benchmark measured 2.55 ms p95 (1190/1200 frames). Hands-on UI slider, pen tablet, and display scaling checks remain manual.

## Iridescent mica paint phase 2

- [x] Expand `Pigments` to 64 bytes (`latent: vec4<f32>`) for linear transport of `mica_mass` and `mica_thickness`, bump native saves to `PIGMENT4` with a `PIGMENT3` load upgrader, and add **Pearl Gold** (`105 nm`), **Interference Violet** (`135 nm`), and **Peacock Teal** (`165 nm`) to the Atelier Rack under **Metallic & Interference**.
- Five targeted DX12 tests (`dx12_sheen_travels_with_loaded_and_mixed_paint`, `dx12_metal_transport`, `dx12_auto_flow_preserves_dirty_pickup_and_independent_supplies`, `dx12_mica_preview`, `dx12_mica_transport`) passed on the RX 5700 XT, and the 120 Hz release benchmark measured 2.01 ms p95 (855/1200 frames). Full-suite DX12 re-run and hands-on UI, pen tablet, and display scaling checks remain pending.

## Agent protocol reliability

- [x] Validate every `apply` event before painting, so a rejected request no longer leaves the session unusable.
- [x] Use the desktop brush contact model for new agent strokes and record the flag. Recording replay is unchanged.
- [x] Reject unknown request and sample fields. Report each stroke's extent and brush load, with warnings for an empty brush, running out of paint and strokes outside the surface.
- All 119 tests passed on the RX 5700 XT, counting reruns. Two tests that failed while the GPU was short of memory passed when run alone. The Soft Mop curve test still read 48-byte pixels after the 64-byte `Pigments` change and passed once corrected. A headless release session confirmed the errors, stroke reports and warnings. Applying 32 strokes took a median 122 ms, against 190 ms in the December 14 build made with a different compiler.
- Three 120 Hz release benchmark runs measured 8.86 to 12.19 ms p95, inside the 16.7 ms target. The December 14 build measured 7.88 and 9.05 ms in the same session. These builds used the GNU Rust toolchain because the MSVC linker was not found. Hands-on pen tablet and display scaling checks remain pending.
- [x] Start in about 2 seconds instead of 25 by keeping compiled shaders on disk and shipping them with releases.
- Validation of the start, on the i5-4590 with the RX 5700 XT: the window opened in 1.3 to 2.6 s, against 23.8 s before and 28.0 s for 0.6.0. `--serve` answered in 1.7 s, against 28.9 s. With nothing saved or shipped the window took 12.7 s. Two recordings render exactly like 0.6.0. Four tests of the store and ten graphics tests pass. The 120 Hz benchmark measured 3.30 ms p95. The new step of the release script works on its own. The whole script and an update from 0.6.0 to such a package have not run yet.
- [ ] Next candidates: the canvas size limit for project readback, sketch events in batches, and stroke reports for the live attachment.

## Painting skill for agents

- [x] Embed a [painting guide](docs/PAINTING_GUIDE.md) for any subject and print it with `guide`. Add an any-subject workflow with seven stages.
- [x] Find pigment recipes for screen colors with `mix`, and say when a color is out of reach.
- [x] Add `set_lighting` to the serve session. List metals, mica, lighting and workflow requests in `capabilities`, and add metal dips and lane cleaning to the recording schema.
- [x] Add the `/pigment` skill with a helper that keeps one headless session open between shell commands.
- A five-pass lighthouse scene was painted through the skill, and its lessons on blending, brush loads and glows went into the guide.
- All 122 tests passed on the RX 5700 XT in small groups, because the full run exhausted system memory twice. The 120 Hz release benchmark measured 3.93 ms p95 (1161/1200 frames). Hands-on pen tablet and display scaling checks remain pending.
- [x] Fix memory growth in long serve sessions. Reading brush loads used four GPU submissions per stroke, and wgpu keeps every command buffer it has needed. Loads now travel with the strokes. Studio stayed at 3.7 to 3.8 GB over 2,348 requests, where it had passed 5.5 GB after 800. 84 requests painted with the old and new builds matched pixel for pixel.
- [x] Encode `.pigment` files without a second full-canvas copy, and let the skill's `start` replace a session whose Studio has crashed.
- A 1920×1080 treasure still life of 209,600 strokes was painted through the skill and tested both fixes.
- [x] Build without Visual Studio, using Rust's linker and the libraries from xwin. See [TESTING.md](TESTING.md#building-without-visual-studio).
- The 32 affected tests passed on the RX 5700 XT. Chrome was using about half the GPU during the benchmark, so both the fixed build (21.6 to 25.1 ms p95) and the earlier one (23.3 ms) missed the 16.7 ms target.
- [ ] Rerun the 120 Hz benchmark for the memory fix on an idle GPU.
- [ ] Next candidates: compare a painting with a reference image, and check the mica names. Under studio light at normal incidence, Pearl Gold reads rose and Interference Violet reads blue.

## In-app updates

- [x] Check GitHub Releases in the background, show **Update available**, verify a signed download and restart into it, with rollback when the new version does not start.
- [x] Add the `pigment-release` tool and `scripts/release.ps1` to package, sign and draft a release. See [Releasing](docs/RELEASING.md).
- All 17 updater tests passed, and the 0.5.0 package downloaded from GitHub over HTTPS.
- [x] Try the whole update in the desktop window with a mouse, using trial builds and a local feed. The button, dialog, tampered download, retry, Cancel, Save, restart with the saved painting, older-paintings warning, rollback and offline start all worked.
- The 120 Hz release benchmark measured 1.97 ms p95 (1199/1200 frames) on the RX 5700 XT.
- `scripts/release.ps1` built, packaged and signed a practice 0.5.1 with a throwaway key. It then built, signed, uploaded and published 0.6.0, the first version that can update itself. The published copy starts, opens a 0.5.0 painting and reads the live update file without errors.
- All 124 Studio tests passed on the RX 5700 XT, counting reruns. Two failed while several test processes were exhausting memory and passed on their own. Run one process per test, because memory grows with every test in a process.
- [ ] Check the button and dialog with a pen and at 150% display scaling.
- [x] The user creates the main and spare update keys before the next release.

## Installing the painting skill

- [x] Install the `/pigment` skill from the Help menu and with `skill install`, and refresh it after an update without touching edited files.

## Moving a stroke (test)

- [x] Drag one finished oil stroke with `Tools → Move Stroke (test)` and repaint everything after it. The user tried keeping the rest close to its old look and chose the full remix only.
- [x] Refuse when the recording does not repaint the same painting, and for ink, gravity and canvases above 2048 × 2048.
- [x] Put **Move stroke** and **Delete stroke** below the canvas tilt and light controls, and bend the selected stroke by dragging its points. **Add point** puts more points where the stroke is clicked; they last until the painting is closed. A deleted stroke stays in the recording without a path, so later events keep their places.
- [x] Explain changing strokes and carried paint in the agent guide.
- [x] Give agents `read_strokes`, `change_strokes` and `undo_strokes` in their own sessions. Checked through `--serve` on a 512 × 320 fish: undo, a repeated pose, a refused request and a saved pose all gave the exact pixels.
- [x] Let an attached agent read and change the stroke selected in the workbench. Checked in a window on the 512 × 320 fish: select, bend, group swing, exact agent undo, a refused retry and desktop undo. The ten stroke and connection tests pass. The full suite has not run on this code.
- [x] Let people select and move several strokes at once.
- [ ] Give the Codex panel the stroke operations.
- [ ] Try the tool with a pen and at 150% display scaling. The user tried it in the window and approved the faint dots.
- [x] Run all tests, and time moves in a 2048-pixel painting with `dx12_measure_moving_strokes`. In the unoptimized test build, with 150 strokes, repainting took 1.8 to 3.7 s after a move. A painting with 18,945 strokes did not finish repainting in 100 s there. Moves in such paintings have not been timed in the release build.
- The full run on `b61f945`, before the buttons and points, was stopped at the user's request: 129 tests passed, none failed and 4 did not run. The stroke tests were rewritten for the full remix and have not run yet.
- Validation so far: the picking test and three DX12 tests pass. They cover undo, both modes, unrecorded paint and a new painting after drying. The 1024 × 1024 benchmark measured 1.93 ms p95 with 1199 of 1200 samples presented. Runs with another program using the graphics card were discarded.

## Release 0.7.0

- [x] Raise the version, write the release notes and describe plates and animation in the README.
- [x] Let the benchmark paint over glass plates with `--benchmark-plates`, ignore the mouse and keyboard, and stop with a message when its window is minimized. Before, someone's typing could interrupt it, and it then waited forever.
- All 194 tests passed on the RX 5700 XT, each in its own process. One ran out of memory beside another graphics test and passed on its own. The download from GitHub over HTTPS passed too. Afterwards only the benchmark's own code changed; the 110 tests without `dx12` in their names passed again on the final code.
- 120 Hz benchmark: 2.68 to 2.97 ms p95 without plates (1178 to 1198 of 1200 frames), and 3.28 ms p95 over three wet plates (1199 frames, one run, in a build with extra logging). Later runs while Chrome used about 45% of the graphics card measured 7.68 and 11.88 ms with plates, and 16.07 to 20.94 ms without, which is over the 16.7 ms target. Repeat both on the final build with other programs closed.
- The release build opens a `PIGMENT3` demo and a `PIGMENT4` painting. Not checked by hand: pen, 150% scaling, and a real mouse on **In-betweens** and the camera.
- [ ] Try the draft by hand, then publish it. See [Releasing](docs/RELEASING.md).

## Saving long films

- [x] Save the drawings of glass plates one after another through one small buffer, and return an error instead of ending the program when there is no memory for it.
- [x] Open such projects without keeping a second copy of all drawings.
- Validation: 81 drawings at 2048 × 872 were saved and opened with every frame the same. Saving added 388 MB with 20, 40 and 81 drawings, where 0.7.0 added 1950 MB with 20. Files from both versions are the same byte for byte. Opening 40 drawings added 4.1 GB instead of 6.9 GB. All 174 tests of the main program passed on the RX 5700 XT, without the three that need special input. The window's own save and its error message were not tried by hand.

## Loading long recordings

- [x] Compile long strokes in steps and release each imported underlayer before decoding the next one. Verified the complete paint and brush report with eight imports followed by one long stroke.
- [x] Settle ink once per recording and resume wet ink for appended strokes and edits. Check identical paint across requests, checkpoint restores and headless rendering.
- [x] Restore checkpoints in 4 MiB pieces. Save and open projects larger than one GPU buffer by layer. Checked both on a DX12 device limited to the size of the paint atlas.
- [x] Keep the painting and its plates if loading another recording fails, including on a late import.
- [x] Drop obsolete checkpoints when an edit on glass rewinds to the original palette.

- [x] Keep `load_recording` and `--render` within a fixed amount of extra memory, and limit checkpoints by bytes as well as by number.
- [x] Load a second recording in a session with glass plates.
- Validation: on the RX 5700 XT, 1,959 events at 2048 × 872 loaded in 2.9 s, against 1.4 s for batches of 48, with the same painting. Loading added 920 MB, and a second time over three glass plates 8 MB. The most in use was 2.8 GB. Before, 512 events already passed 4.5 GB, where the test stopped. At 1024 × 436, changing the second of about 350 strokes took 0.8 s instead of 1.8 s, with the same picture. All 178 tests of the main program passed, without the four that need special input or memory. The original hang at 13.3 GB was not reproduced, because this computer had too little free memory for it. What filled the memory is gone.

## Animation on glass plates

The user chose separate glass plates as the base for animation. Each step brings its agent operations and guide section with it. Animation comes before a release.

- [x] Prove the plates: `src/plates.rs` stacks films of wet paint with the existing glaze optics. A test shows that two plates look exactly like the same paint laid in place. A 1024 × 576 film with 48 frames, a slid fish in 8 drawings, a held background and held seaweed stacked in about 10 ms per frame on an RX 5700 XT. One fish drawing took 0.11 s to paint and 5 MB to keep, because films hold only the painted part.
- [x] Plates in the workbench, projects, `--serve` and attached agents: add, name, hide, reorder, slide, delete and bring back. The stack stays visible while painting on one plate. Each plate has its own palette, brushes, recording and undo. The agent guide has a section.
- [ ] Give the Codex panel the plate operations, and allow ink with plates.
- [x] Run all tests and measure the 120 Hz benchmark with plates in use. See [Release 0.7.0](#release-070).
- [ ] Try plates, **In-betweens** and the camera with a mouse and a pen, and at 150% scaling.
- Validation of the plates: 25 targeted tests pass, including exact switching, sliding, saving, undo and stroke changes on glass. A 1024 × 576 scene with three plates gave exact pixels through `--serve` and from an attached agent. Hiding, renaming, reordering, sliding and painting on a slid plate were tried with a mouse in the window. The full suite has not run on this code. The 120 Hz benchmark without plates measured 1.95 ms and 1.76 ms p95, as before. A first run at 10.34 ms, while Chrome used 68% of the graphics card, was discarded.
- [x] Select several strokes on a plate, name them as a part, and move, turn or scale them.
- Validation of the parts: 24 targeted tests pass, two of them on the graphics card for changed strokes. Through `--serve`, an outline named a fish tail of 7 strokes; turning it took 0.5 s, and undo and a repeated turn gave the exact pixels. With a mouse in the window: loop, moving the cross to the joint, turning, scaling, splitting up, picking one stroke, Ctrl+click and deleting two strokes, with undo of the turn, scale and split. Not seen in the window yet: typing a new part name, undoing a delete of several strokes, and an attached agent changing several selected strokes. The full suite has not run on this code.
- [x] Frames for each plate: add, copy, reorder, hold and play.
- [x] Onion skin.
- [ ] Open a saved `.pigment` film in a `--serve` session. Agents can write one, but only the window opens it.
- [x] Export looping GIFs, numbered images and video.
- [x] In-betweens from two poses, with easing.
- Validation of the in-betweens: the middle one looks like the same pose painted directly, within 2 of 255 steps. Through `--serve`, a fish tail with two poses became an 8-drawing swim cycle; three in-betweens took 1.6 s, and 0.45 s the second time. In the window, a test build added, removed and repainted four of them. Not tried yet: clicking the button and its settings by hand, and an attached agent. The full suite has not run on this code.
- [x] Camera moves with depth between plates.
- [x] Composite all coats across submissions, including more than 510 coats. Checked the oldest uncovered mark with and without a camera on DX12.
- Validation of the camera: 5 tests of its path and shake, a check of its shader, and one on the graphics card pass, as do the earlier tests of plates, frames, films, onion skin and in-betweens. Through `--serve`, a blizzard with five depths pushed in and shook as planned. A 48-frame move at 2048 × 1152 with three plates was saved as MP4 in 3.9 s. In the window, a test build turned the wheel, dragged, undid both and switched the camera off through the same functions the mouse calls. Not tried yet: a real mouse or pen on the camera, its settings, **Distance** in the plates list, 150% scaling, and an attached agent. The full suite and the 120 Hz benchmark have not run on this code.
- [ ] Optional paint wobble.
- [ ] A guide chapter on animating well. Test it with a new agent that makes a short film from the guide alone.

Open points from the proof:

- Thin characters let the background shine through, so passing over light and dark water changes their color. That is right for paint. The guide should say to lay a white coat below a character that has to look solid.
- Films do not keep the direction of metallic brush marks, which lies in the dried layer.
- Slides move by whole pixels. Very slow slides and turning need resampling.
