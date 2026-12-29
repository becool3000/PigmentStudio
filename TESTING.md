# Build and validation

After a release build run `python .claude/skills/pigment/scripts/quickstart.py all --out target/fresh-lessons` with a new output path. Inspect landscape/inlet.png, palette/mixes.png and assets/library.png. The recover lesson checks every resumed PNG against uninterrupted output. Run the ZIP copy from demos with no --studio override to check discovery.

Run these commands from the project root with the Rust MSVC toolchain and Windows C++ build tools installed.

> [!IMPORTANT]
> **Only One Build at a Time (Windows File Locking):**
> Never start a compile or test build while the application window is open. Windows locks active `.exe` binaries on disk, causing `os error 5 (Access is denied)` during linking. Always close the running instance (or ask the user to close it) before running `cargo build` or `cargo test`. After `cargo build --release --locked`, start `target\release\pigment-studio-ink.exe` for manual testing. The user's Desktop shortcut opens their installed release instead.

```powershell
cargo fmt --check
cargo clippy --all-targets
cargo test --locked
cargo run --release --locked -- --benchmark
cargo run --release --locked
```

## Automated test suite

Run `cargo test --locked serve:: -- --test-threads=1` for inspection filters, gesture expansion, physical palette pickup, wet maps and branch replay. Run `cargo test --locked agent_` for the embedded examples and installed skill. In View → Studio Inspection, change the preview and refresh it after a stroke. Confirm pen taps on the floating window leave the painting untouched and repeat at different Windows display scales.

For a cold desktop launch, confirm the loading splash appears before the workbench, drag it by its body, and check that it dismisses when the workbench window opens. Repeat at a higher Windows display scale. CLI commands and the benchmark should open without the splash.

Studio keeps compiled shaders in `%LOCALAPPDATA%\Pigment Studio\shaders`. After a shader changes, the next start compiles it again, which takes up to 13 seconds. To time such a start, point `LOCALAPPDATA` at an empty folder for that run.

On a source build with an empty shader cache, check that all eight paint shaders and both UI shaders have separate bars. Paint shaders can finish in any order. Check that the brush moves and the line at the bottom changes every four seconds. Launch again with the same cache and verify that the splash closes without waiting for the next line. Run `cargo test --locked shader_progress` to check independent worker updates.

The automated suite (`cargo test --locked`) exercises both CPU math and GPU Direct3D 12 compute shaders:

- **`tests::canvas_zoom_anchors_at_the_cursor_and_pan_moves_the_view`**: Verifies viewport projection, zoom cursor stability, and clamped pan limits.
- **`tests::undo_restores_swatches_and_load_state`**: Verifies that CPU session state (swatches and brush load percentages) accurately restores upon undo.
- **`tests::dx12_oil_workbench`**: An exhaustive Direct3D 12 test executing on your GPU adapter. It validates:
  - Spectral Kubelka-Munk reflectance against CIE 1931 D65 reference values.
  - Pigment mass conservation across brush pickup and deposition passes.
  - Palette dab placement and collision checking (`CheckTubes`).
  - Flat brush 3-lane transfer and orientation differences (0° vs 90°).
  - Swatch sampling and extraction.
  - Ink pooling, fluid gravity dripping (`AdvanceInk`), and drying transitions.
  - GPU undo snapshot restoration and sRGB 1024×1024 PNG export.

## Performance benchmark

The release benchmark tests continuous rendering under heavy input load:

```powershell
cargo run --release --locked -- --benchmark
```

Run the same input workload with the swept palette knife using `cargo run --release --locked -- --benchmark-knife`.
Use `cargo run --release --locked -- --benchmark-flat` for the hog-bristle flat.
Use `cargo run --release --locked -- --benchmark-filbert` for the Filbert.
Use `cargo run --release --locked -- --benchmark-fan` for the Fan.
Add `--benchmark-plates 3` to paint on the top one of three glass plates, all covered with wet paint.

- Seeds a wet underpainting with a preloaded 64 px brush.
- Dispatches 1,200 synthetic inputs at 120 Hz over 10 seconds.
- Enforces a **p95 total frame latency target of <= 16.7 ms** (consistent 60+ FPS).
- Reports stage percentiles: acquire, encode, GPU and submit, and present.

## Idle processor use

Open the release build on an untouched painting, move the pointer off the window and wait a few seconds. Then run this, which should print close to zero:

```powershell
$studio = Get-Process pigment-studio-ink; $before = $studio.CPU; Start-Sleep 10; $studio.Refresh(); $studio.CPU - $before
```

Nothing redraws the window unless something asks for it. After changing anything that updates without input, such as a notice, a preview or a background job, check that it still appears while the mouse is still.

## Standalone agent portrait acceptance

Copy the built executable and a reference image into a fresh folder outside the repository. Run the agent against that executable and use its built-in help, capability response, and portrait workflow.

1. Start a blank session. Paint construction and a monochromatic underpainting, then capture and review a thumbnail before adding color.
2. Paint skin-tone swatches on the palette and use `inspect_palette` to confirm the colors and wet pigment masses.
3. Build up color and blend selected transitions. Capture a feature at native resolution, revise it, and capture the same region again.
4. Save a color PNG, a native `.pigment` project, and the recording JSON. Open the project in Studio. Replay the recording in a fresh process and compare the resulting PNG pixels with the saved export.

## Windows tablet and interactive checks

Run these hands-on checks with a pen tablet or mouse:

1. **Display scaling:** Verify canvas and palette alignment at 100% and 150% Windows DPI scaling.
2. **Pressure ramp:** Draw with a light touch and ramp up to full pressure; confirm smooth bristle spread without stepped jumps.
3. **Boundary handling:** Start drawing on canvas, drag off the window boundary or over docked chrome, and re-enter while pressed. Verify that strokes terminate cleanly without ghost lines or trapped state.
4. **Flat brush angle:** Set angle to 0° and draw a vertical stroke; set to 90° and draw along the same path. Verify that 90° presents the broad edge and creates a wider mark.
5. **Wipe rag and clean brush:** Swipe across the wipe rag to reduce paint load by 10% per swipe; click **Clean brush** to purge all paint back to 0% (Empty). Verify the load bar and percentage text update accordingly.
6. **Ink pen dripping:** Switch to **Ink Pen**, press down firmly (>56% pressure), and pause. Verify that ink pools at the tip and continues dripping downward under gravity after lifting.
7. **Undo:** Perform painting, swatching, and dabbing actions; press `Ctrl+Z` or click **Undo** (up to 64 steps via deep undo) to confirm step-by-step restoration.
8. **Rapid pen input:** Start a stroke with very light pressure, then press harder without lifting. Lift while moving sideways and hover across the canvas. Confirm that paint stops at the last point of contact. Tap a color jar, make a short stroke immediately, then repeat with other jars and the Clean brush control. Confirm that each new stroke starts with the latest brush load.
9. **Independent brush loads:** Dip the Flat and Knife in different jars. Switch between them, clean one, and verify that the other keeps its paint. Use a clean brush to lift wet palette paint, click **Clean brush** even if the meter says Empty, and try a stroke on bare canvas.
10. **Window placement:** Move and resize Studio, close it, and relaunch. Verify that the normal bounds return after closing from a maximized window. Repeat after changing display scaling or disconnecting the monitor that hosted the window. Confirm the window fits within the remaining work area.

## Troubleshooting

- **Direct3D 12 adapter initialization fails:** Check graphics driver updates. Ensure the Windows display adapter supports Direct3D 12 Feature Level 11_0 or higher.
- **Tablet pressure not recognized:** Ensure the tablet driver supports Windows Ink / `WM_POINTER` APIs. If input falls back to mouse mode, strokes will use default mouse pressure (65% for oil, 87% for ink).
- **Shader compilation error:** Inspect WGSL syntax in `crates/pigment-engine/src/paint.wgsl`. If validation errors occur, run with `RUST_BACKTRACE=1` to pinpoint the failing pipeline descriptor.

## Pen input diagnostic trace
Launch with the environment variable PIGMENT_INPUT_TRACE=1. The session retains the latest 4,096 input diagnostic entries in memory. Hover without touching, draw and lift, then press F12 to write %TEMP%/pigment-input-trace.txt. Closing the app also writes the trace. Disable the variable for ordinary sessions. Test rapid jar-to-canvas taps and undo while touching, then lift and hover again. Verify a real mouse can still paint and widget presses receive their releases.

## Note evidence

Run `cargo test --locked note -- --test-threads=1` for the DX12 note capture and existing diagnostics checks. In Studio, tilt the swatch demo, pin a note to the wet stroke, and open its evidence folder. Confirm that `canvas.png` preserves the projected canvas and `note.json` records the tilt, light, zoom and sampled paint. Use **Copy note** to paste the report into chat and attach `canvas.png` when needed. For a bug that needs the exact paint state, save and share the `.pigment` project as well.

## Studio environment reflections

Run `cargo test --locked dx12_studio_environment_small_stroke_tilt_sweep -- --nocapture` to render a small off-center black mark across a 7 by 7 tilt grid for matte, satin, and high gloss.

Outputs are `target/studio-tilt-sweep.png`, `target/studio-tilt-sweep.csv`, and `target/studio-environment.png`. In the contact sheet, each seven-row block is one finish (matte, satin, high gloss). Columns sweep yaw from -45 to +45 degrees in 15-degree steps; rows sweep pitch in the same order. The CSV reports mean and maximum red-channel reflection-only sRGB values on the interior of the mark. These are display diagnostics, not measured gloss units. Dark room reflections are expected and are not failed angles. Check continuity, recognizable room transitions and roughness differences across the sheet.

Enable **Reflection only** under **3D Impasto & Studio Light** to inspect reflected radiance independently of pigment body color. Pin a diagnostic note when comparing results; captures record the debug state. Verify with a tablet at 100% and 150% Windows scaling and confirm Dry preserves appearance while locking transfer.

## Explicit agent materials

Run `cargo test --locked material -- --nocapture --test-threads=1` for preset validation and DX12 loading, mixing, lane, custom-jar, Auto Flow and recording replay coverage. A quarter-load of matte followed by a quarter-load of high gloss with `clean:false` should retain the same pigment recipe and mix to reflection strength 0.56 and roughness 0.47. Public CLI validation should save resolved numeric materials, reject invalid requests without advancing revision, and reproduce identical pixels in a fresh replay.

## Layered finish tilt sweep

Run `cargo test --locked dx12_layered_finish_tilt_sweep -- --nocapture --test-threads=1`. The fixed black pigment patches compare gloss over matte, an equal-mass wet blend, and matte over gloss at all nine combinations of -45, 0 and +45 degrees of yaw and pitch.

The CSV at `target/layered-finish-tilt.csv` records the same surface material and paint masses returned by agent pixel inspection alongside the rendered red-channel samples. The reflection-only contact sheet at `target/layered-finish-tilt.png` shows top to bottom: gloss over matte, blend, matte over gloss, with wet and dry rows for each. Columns vary yaw fastest, then pitch. The test compares complete lit and reflection frames before and after Dry within one 8-bit code value and checks that wet paint mass moved into the dry layer.

## Interactive painting HTML

Run `cargo test --locked dx12_interactive_html_export -- --nocapture --test-threads=1`. It writes `target/After the Rain.html` from a DX12 replay and verifies the map sizes, starting tilt, and unchanged Studio display. Open that file in a WebGL 2 browser with networking disabled, then drag the panel and toggle **Reflection only**. For desktop validation, use **File → Share Painting → Interactive Painting (HTML)** on a project and reopen the selected file in the browser.

## Animated GIF export

Run `cargo test --locked dx12_animated_gif_export -- --nocapture --test-threads=1`. It writes `target/After the Rain tilt.gif` and `target/After the Rain reflections.gif`. It also writes `target/After the Rain light.gif` and `target/After the Rain light reflections.gif` with fixed tilt and a ±30° light sweep. Check the Light pad against the azimuth and elevation sliders and confirm Reset light restores 315° and 45°. The orbit and orbit reflections GIFs use 80 frames at 200 ms each. Check that the preview plays while idle, pauses when scrubbing, and stops on close. Check motion reset, the three export sizes and direction changes. The regression verifies a 4.5° clockwise step at 82° elevation, 48 frames for the original modes, continuous repeat, frame delays, a shared palette, distinct lit and reflection views, and unchanged Studio display after capture.

Run `cargo test --locked dx12_gif_preview_matches_custom_orbit` to compare DX12 preview pixels to an unquantized export frame with a reversed, offset 4° orbit. The test also checks a custom delay and restoration of Studio lighting and pixels.

## Unsaved painting protection

Check that opening a saved project shows its filename in the title bar. After painting, the title gains an asterisk. Try File → New Painting… → Create Blank Painting, Open Project, Open Recent, a demo, File → Exit, and the window close button. Each should offer **Save**, **Discard**, and **Cancel**. Cancel keeps the title and painting. Canceling Save As or receiving a save error also keeps the painting. A completed save clears the asterisk for its saved revision and resumes the requested action. Save an untitled painting and verify its name changes only after a successful save.

## Saved project view

Run `cargo test --locked dx12_native_project_restores_tilt_and_neural_gloss -- --test-threads=1` to check pixel-identical native save and reopen with both Neural Gloss settings and nonzero tilt. In Studio, toggle Neural Gloss or tilt a saved project and verify the title gains an unsaved marker. Save, change the view again, then reopen through **File → Open Recent** and confirm the saved view returns.

## Saving long films

Run `cargo test --locked dx12_plates_are_saved` and `cargo test --locked dx12_a_save_without_memory` to check that plates saved in pieces give the same file, and that a save without enough memory returns an error, leaves the earlier file alone and keeps the painting open.

`cargo test --release --locked dx12_a_long_film -- --ignored --nocapture` paints 81 drawings at 2048 × 872, saves and opens them and compares every frame. It needs about 5 GB of graphics memory, so close Studio first. It prints how much memory saving and opening took, and fails if saving took more than the painting, one full drawing and 200 MB.

## Loading long recordings

Run `cargo test --locked dx12_a_loaded_recording` to check that `load_recording` paints the same as `apply`, before and after changes to earlier strokes and with glass plates in the session.

`cargo test --release --locked dx12_a_long_recording -- --ignored --nocapture` loads 1,959 events at 2048 × 872 twice, the second time with three glass plates in use. Close Studio first. It prints the time and memory of each step, and fails if one adds more than 2 GB. Loading should take about two seconds longer than batches, for its checkpoints.

### Replay and glass regressions

Run each filter separately with `cargo test --release --locked <filter>` so DX12 resources are released between tests.

| Filter | What it checks |
| --- | --- |
| `dx12_failed_recording_load` | A missing file or a failed initial or late import preserves the active and parked drawings. |
| `dx12_glass_rewind` | Deleting a stroke before the first checkpoint and moving a later stroke gives the same paint as a fresh drawing. |
| `dx12_checkpoint_and_project` | Checkpoint restore, edit undo, native save and reopen work when the combined painting exceeds the device buffer limit. |
| `dx12_ink_matches_render` | Wet ink matches headless replay across checkpoints, edits, undo and separate requests. |
| `dx12_deep_glass` | A mark remains visible under more than 510 coats painted elsewhere, including through the camera. |
| `dx12_replay_streams` | The compiler releases each imported image, splits a long stroke, and preserves paint and brush reports. |

## Recording label and 4K demo

The 4K Mixing Matrix is bundled as `demos/uhd-mixing-matrix.json` and replayed at 3840 × 2160 by **File → Open Demo**. To generate a shareable native copy, run `pigment-studio-ink.exe --render demos/uhd-mixing-matrix.json --out target/uhd_mixing_matrix_4k.pigment`. **File → Recording → Apply Recording to Current Painting…** appends a recording instead of opening a new painting.

The unsaved-changes check uses a Studio modal. Verify that the window close button displays **Save**, **Discard**, and **Cancel** inside the main window, and that Escape cancels.

## Gold and silver optics

Run `cargo test --locked -p pigment-engine conductor_limits` for the normal and grazing Fresnel limits. Run `cargo test --locked dx12_metal_preview -- --nocapture` to compare identical marks at −30°, 0° and +22° yaw. The output `target/metals.png` shows gold above silver. The test checks tilt response, color separation, unchanged albedo and original display restoration after redraw.

Run `cargo test --locked dx12_metal_transport` to verify wet concentrations, drying, native reload, jar refill with Auto Flow and recording replay into a selected Flat lane. The swatches in `target/metal-mixes.png` are gold, silver, gold with silver, and gold with red.

### Metallic flakes

Run `cargo test --locked dx12_metal -- --test-threads=1`. The alignment test renders the same deposit with horizontal and vertical directions at −15°, 0° and +15° yaw in `target/metal-flakes.png`. It checks directional contrast, tilt response, undo and dry appearance. The crossed-strokes test renders swept gold and silver, compares native reload pixels, then writes `target/Brushed metals.gif` with a 14° orbit.

## Neural metallic flakes

Run `python calibration/train_flakes.py` from the repository root with NumPy to fit and regenerate the embedded WGSL weights. The training target averages a compressed GGX distribution over 384 facet orientations. The held-out check compares estimates with that synthetic average, excluding visibility, tint, environment and final image processing.

Run `cargo test --locked dx12_metal -- --test-threads=1 --nocapture`. The crossed-stroke test checks unchanged albedo and a visible response to Neural Gloss. Inspect `target/flake-comparison.png` with Neural Gloss off on the left and on on the right. Compare the silver glints near the upper ends of the strokes.

## Updates

Run `cargo test --locked -p pigment-update` for version comparison, signatures, interrupted and altered downloads, file swapping and rollback. It uses a local server and no GPU. Add `-- --ignored` to download the real 0.5.0 package from GitHub.

To try a whole update without publishing, make a throwaway key with `pigment-release keygen --throwaway`, set `PIGMENT_UPDATE_TEST_KEY` to the public half it prints, and build two versions. Such a build trusts only that key and reads the address in `PIGMENT_UPDATE_FEED`. Copy the older build outside the repository, because source builds never update. Serve the newer package at `/download/vX.Y.Z/` and its two description files at `/latest/download/`. Check these cases:

1. The button appears after the window opens, the dialog lists the changes, and **Later** leaves everything alone.
2. An unsaved painting prompts before the restart, **Cancel** keeps the window open, and a saved painting reopens in the new version.
3. A package whose program exits at once brings the old version back with an explanation and is not offered again.
4. With no server running, Studio opens and paints as usual.

Clear `PIGMENT_UPDATE_TEST_KEY` afterwards.

## Building without Visual Studio

Rust includes a linker, so it only needs Microsoft's libraries. [xwin](https://github.com/Jake-Shadle/xwin) downloads them to any drive without administrator rights. Read [Microsoft's license](https://go.microsoft.com/fwlink/?LinkId=2086102) first, because `--accept-license` accepts it for you:

```powershell
xwin --accept-license --cache-dir D:\xwin\cache splat --disable-symlinks --use-winsysroot-style --copy --output D:\xwin\winsysroot
```

Then add this to `%USERPROFILE%\.cargo\config.toml`, using the version folders that xwin created:

```toml
[target.x86_64-pc-windows-msvc]
linker = "rust-lld"
rustflags = [
    '-Lnative=D:\xwin\winsysroot\VC\Tools\MSVC\14.44.17.14\lib\x86_64',
    '-Lnative=D:\xwin\winsysroot\Windows Kits\10\Lib\10.0.26100\ucrt\x86_64',
    '-Lnative=D:\xwin\winsysroot\Windows Kits\10\Lib\10.0.26100\um\x86_64',
]
```

The usual `cargo` commands then work unchanged. The libraries take about 650 MB, and the cache can be deleted afterwards.

## Browser prototype

With the local server below and Playwright available to Node, run `node scripts/test-web-phase-a.cjs chrome` and repeat with `msedge`. Check synthetic pressure batching, cancellation, touch, fresh captures, undo eviction and isolated benchmarking. Repeat on hardware with a resting palm and a real pen. Check Escape and both Edit menu clears during desktop sampling. Simulate surface acquisition failures and device loss separately.

This needs `rustup target add wasm32-unknown-unknown` and [wasm-pack](https://github.com/rustwasm/wasm-pack). Build and serve the page from the project root:

```powershell
wasm-pack build crates/pigment-web --target web --no-typescript --no-pack --out-dir www/pkg --locked --target-dir ../../target/web
```

```powershell
python -m http.server 8931 --bind 127.0.0.1 --directory crates/pigment-web/www
```

Open http://localhost:8931 in Chrome or Edge. With the setup from [Building without Visual Studio](#building-without-visual-studio), first set `LIB` to its three library folders, separated by semicolons. Cargo does not pass the `rustflags` on to build scripts when it builds for a browser.

Paint with each brush, mix two pigments on the palette and paint with the mixture. Fill jars from the palette and the canvas, dip into one, empty one and undo. Tap Fill Jar on bare canvas and confirm that no jar appears. Dry, undo, clear the canvas and clear the palette. Aim the light by dragging and with the arrow keys, then reset it. Save a PNG with and without the transparent background from the File menu. Compare the page with the desktop window at a wide size and below 1,180 px. With a tablet, check light and firm pressure, hovering without contact, and a hand resting on the screen. **View → Run 10-Second Speed Test** paints the stroke of the desktop's `--benchmark` and shows the time from input to finished paint. Keep the page in view, because browsers slow hidden pages down.

## Painting skill

Run `cargo test --locked agent_skill` for installing, keeping edited files, refreshing after an update and following a moved Studio. To try it without touching your own skills, set `CLAUDE_CONFIG_DIR` to an empty folder, run `skill install`, then run `python <folder>\skills\pigment\scripts\studio.py cli guide`.

## Production performance

Run `cargo test --locked dx12_serve_ -- --test-threads=1`, `cargo test --locked production::tests -- --test-threads=1`, and the release 120 Hz benchmark separately. Run `python scripts/test-production.py target/release/pigment-studio-ink.exe` to exercise concurrent workers, pause and resume, exclusive ownership, 8/16-bit output, skip, missing output recovery and refusal to replace a corrupt file.

Use `python scripts/benchmark-passes.py target/release/pigment-studio-ink.exe recording.json.gz --chunk 64 --reference painting.png` on a standalone current-brush recording. This compares 64-event apply requests with profiled bulk passes of at least 1,024 events and requires identical PNG bytes. For equal submission sizes use `--chunk 1024`. Add `--runs 2 --output-dir target/compare-new` to reverse order on the second pair, save PNGs and record timings. Choose a new destination. See [the 0.7.1 measurements](docs/PERFORMANCE_071.md). Keep the machine on mains, repeat on an idle GPU, and record timings, canvas dimensions, command settings and output differences. Separately check foreground priority by bringing the desktop to the front while a queue is running.

## Procedural painting

Run `cargo test --locked dx12_procedural_recipes_round_trip -- --test-threads=1` for all seven tools, file reuse, seed changes, strict validation and recording replay. Run the JSON examples in `guide PROCEDURAL_PAINTING.md` in a fresh headless workspace. Inspect the two wet passes before reusing the recipe. Check the same seed against an identical starting canvas and brush state.

## Streaming animation (0.7.3)

Run `python scripts/test-streaming.py target/release/pigment-studio-ink.exe` on Windows with DX12. The test exports a moving grass plate as PNG and MP4, checks plate restoration, rejects overwrites and missing or damaged prefix frames, resumes at frame five and compares all eight PNGs byte for byte with editable interpolation.

## DX12 relighting (0.7.4)

Run `cargo test --locked dx12_neural_gloss_reference -- --nocapture` for a 64 by 64 sweep of film mass and normal Z. The production shader must give finite results within 0.000001 of the independent CPU calculation. For performance and visual comparisons follow the [relighting protocol](docs/PERFORMANCE_074.md).

## Headless film recovery

Run `python scripts/test-film-resume.py target/release/pigment-studio-ink.exe` on Windows with DX12. It starts two independent processes, checks the retained drawing counter and invalid offsets on both axes, then saves and reopens a film with camera keys, holds and offsets. It verifies the three PNG frames byte for byte, rejects a damaged project without changing the current film, edits an earlier drawing, saves a second version and checks the other drawing is unchanged. Finally it restores a board-only painting in the same session.

## Film safeguards (0.7.4)

Run `python scripts/test-film-safeguards.py target/release/pigment-studio-ink.exe` with DX12. Check the adapter, measured copy size versus forecast, count and large input limits, proposed timing, MP4 setup, transparent board and camera warnings, streamed PNG restart, damaged prefixes and no output changes. Run `cargo test --locked drawing_warning_thresholds` for the byte boundaries at 70%, 85% and 95%.

## Headless reliability (0.7.4)

Run `python scripts/test-reliability.py target/release/pigment-studio-ink.exe`. The test uses an isolated temporary directory and terminates only its own child after native snapshots complete. It compares the recovered PNG with the saved film, checks idle rotation, disabled and custom directories and the final save on stdin close. It checks field diagnostics, cancels monitored painting, replay and both film writers after work starts, and verifies the session can continue. On Windows, holding progress.json open for 45 ms reproduced a sharing failure during export. The regression test holds it for 150 ms and verifies a completed export after the reader closes. Run `cargo test --locked serve::diagnostics` to check error classification.

Run `python scripts/test-skill-recovery.py target/release/pigment-studio-ink.exe` to exercise the skill helper. It makes its own empty recovery directory unavailable, verifies that stop returns a failure and the session remains available, restores the directory, retries and checks the native file and process exit code.

## Windows and browser parity

Serve the built www directory on loopback port 8931 as above. With Playwright available to Node and the wasm-pack build environment set up, run `./scripts/web-parity.ps1` or pass msedge. The ignored DX12 test writes a 29-action fixture and buffers under target/parity. Chromium replays each action on the live tools. Compare canvas and palette within one byte per channel, jar slots at each sample, final undo depth, and pigment lanes for brushes, jars and two sampled points within 1e-5 times max(1, absolute reference). This checks selected masses, not every hidden pixel.

Run `node scripts/web-recovery.cjs` on the same server. The compact fixture compares canvas hash, jar bytes and undo depth after reload. Also force device loss manually and check the reload control. Test without storage and check the warning.

Run `node scripts/web-studies.cjs` to exercise pause, speed and completion of both examples. The recovery script destroys the WebGPU device and saves target/web-handoff.json and target/web-handoff.png. After a release build run `python scripts/check-web-handoff.py` with Pillow installed. A synthetic loss does not replace real driver and tablet testing.

### Portfolio

Serve crates/pigment-web/www on port 8931 and run `node scripts/web-portfolio.cjs` with Playwright installed. Pass msedge for Edge. The gallery test checks deferred video requests, reduced motion, frame wrap, download integrity, narrow layout and both videos. Inspect light and dark backgrounds at actual size. To rebuild the two sprite sheets with FFmpeg on PATH use `python scripts/portfolio-sprites.py` after a Windows release build.

### Installable painter

Serve the complete built www directory over HTTPS or localhost, including pkg. Increment the cache version in sw.js whenever deploying changed painter files, including the WASM bundle. Close existing tabs after saving art to allow activation. For development unregister the worker and clear its cache when working on the shell.

Run `node scripts/web-pwa.cjs` and pass msedge for Edge on the same local server. Tests emulate six touch viewports and compare the canvas before and after offline reload. Portfolio files stay online. On real devices verify home screen installation, safe areas, pen pressure, palm rejection, downloads and offline relaunch after the first connected launch. Never rely on same-tab recovery across launches.

### Pocket preview

Use the same wasm-pack environment as the browser prototype. From the repo root run
```
wasm-pack build crates/pigment-web --target web --no-typescript --no-pack --out-dir pocket/pkg --locked --features pocket --target-dir ../../target/web
python -m http.server 8932 --bind 127.0.0.1 --directory crates/pigment-web/pocket
```

Run `node scripts/pocket.cjs` with Playwright. Serve the pocket folder as its own HTTPS origin on devices. For USB debugging use Chrome port forwarding for localhost:8932. Keep the default Studio build in www/pkg. Bump Pocket's service worker cache version with each shell or engine deployment. Save PNG before closing. Recovery is limited to the current tab.
