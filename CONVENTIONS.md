# Project conventions

Use standard Rust naming. Files, modules, functions, and fields use `snake_case`. Types and traits use `PascalCase`. Constants use `SCREAMING_SNAKE_CASE`.

The repository is a Cargo workspace with five crates:
- `.` (`pigment-prototype` -> binary `pigment-studio-ink`, `GPL-3.0-only`)
- `crates/pigment-engine` (`pigment-engine`, `MIT` — spectral Kubelka-Munk math & WGSL shaders)
- `crates/pigment-blender` (`pigment-blender`, `MIT` — C-ABI native GPU bridge for Blender 4.2+)
- `crates/pigment-update` (`pigment-update`, `GPL-3.0-only` — signed updates, plus the optional `pigment-release` publishing tool)
- `crates/pigment-web` (`pigment-web`, `GPL-3.0-only` — browser prototype, built for `wasm32` only)

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | App entry, winit event loop, egui UI layout, viewport zoom/pan, FPS HUD, cursor ring, and stroke dispatch. |
| `src/gpu.rs` | wgpu Direct3D 12 device setup, `CanvasDims` (`128..=4096`), command encoders, atlas layout, and PNG export worker. |
| `crates/pigment-engine/src/paint.wgsl` | WGSL compute shaders for Kubelka-Munk evaluation, swept-capsule strokes, gravity flow, 3D impasto lighting, and ink/charcoal. |
| `src/pen.rs` | Win32 window subclassing, `WM_POINTER*` message handling, pressure extraction, and palm rejection. |
| `src/pigment.rs` | CPU colorimetry wrapper over `pigment-engine` (CIE 1931 2° observer, D65, $K$/$S$ spectra, sRGB/substrate uplift). |
| `src/stroke.rs` | Stroke state machine, swept-capsule contact stepping (`legacy_sweep` support for `v1`/`v2`), and ink dwell detection. |
| `src/splatter.rs` | Velocity- and whip-driven Jackson Pollock splatter engine and 5 one-click presets. |
| `src/workbench.rs` | Workbench session state, adaptive undo history, brush sizing/angle, swatch strip, and pigment dossiers. |
| `src/recording.rs` | `pigment-studio-recording-v3` JSON format (with `v1`/`v2` auto-upgrade), `--render`, and `--batch` runner. |
| `src/serve.rs` | Persistent `--serve` JSON-RPC daemon with RLE GPU checkpoints and non-destructive stroke editing. |
| `src/stroke_parts.rs` | Parts: picking several strokes, naming them, and turning and scaling them together. |
| `src/plates.rs` | Glass plates: films of paint that lie over each other and slide, and the drawing on the easel. |
| `src/plates/film.rs` | The drawings of each plate one after another, holds, frames and shared copies. |
| `src/in_betweens.rs` | Works out and paints the drawings between two poses, for the window and `--serve`. |
| `src/camera.rs` | The camera of a film: its keys, the way between them, shaking, and where a plate shows. |
| `src/shader_cache.rs` | Keeps compiled shaders on disk, answers wgpu's calls to the Windows shader compiler and compiles all of them for a release. |
| `src/shader_progress.rs`, `src/startup_splash.rs` | Track startup shader stages on the pipeline workers and draw them on the native splash thread. |
| `src/lens.rs`, `lens.wgsl` | Lays films of paint enlarged and shifted by parts of a pixel, as the camera sees them. |
| `src/film_export.rs` | Writes a film as GIF or numbered images, picture by picture on another thread. |
| `src/film_export/video.rs` | MP4 videos with the encoder of Windows. |
| `src/plates/onion.rs`, `onion.wgsl` | The onion skin: outlines of the neighbor drawings over the picture. |
| `src/plates/file.rs` | Plates and their drawings in a project file. |
| `src/frames_panel.rs` | The frame strip below the canvas, scrubbing, playback and saving films. |
| `src/frames_panel/between.rs` | The settings of in-betweens, and painting them step by step. |
| `src/frames_panel/camera.rs` | The camera button, dragging, zooming, its settings and undo. |
| `src/plates_panel.rs` | The plates list, the slide tool and plate requests in the window. |
| `src/production.rs`, `src/production/` | Resumable PNG manifest, worker processes and Windows resource checks. |
| `src/serve/procedural.rs` | Seeded oil marks, layered recipe instances and versioned recipe files. |
| `src/serve/bulk.rs` | Headless pass preparation and GPU timestamps. |
| `src/serve/checkpoints.rs` | Copies of the painting between events, so changing an earlier stroke repaints only what follows. |
| `src/serve/stroke_changes.rs` | Lets agents read, move, bend, redraw and delete finished strokes by id or group, with undo. |
| `src/project.rs` | Lossless `PIGMENT1` binary `.pigment` save/load with `u32` PackBits RLE compression. |
| `src/notes.rs` | Pinned canvas diagnostic notes (`notes.json`) and GPU pixel/layer inspection. |
| `src/benchmark.rs` | 120 Hz synthetic stroke benchmark tracking p95 latency across acquire, encode, GPU submit, and present. |
| `src/stroke_move.rs` | Repaints a recording after one stroke moved, bent or was deleted, on a second canvas and over several frames. |
| `src/move_tool.rs` | The Move Stroke tool: picking, dragging, bending, deleting, its panel and undo. |
| `src/agent_skill.rs` | Installs and refreshes the `/pigment` skill for Claude Code. |
| `src/updates.rs` | Background update check, toolbar button, update dialog and restart. |
| `src/window_placement.rs` | Multi-monitor / DPI-safe window bounds persistence. |
| `crates/pigment-web/src/lib.rs` | Compiles the desktop's paint, stroke and pigment modules for the browser, and stands in for the two types of its film modules. |
| `crates/pigment-web/src/painter.rs`, `screen.rs` | The browser's painting session, undo, light, PNG export, frames and timings, and the two HTML canvases it draws on. |
| `crates/pigment-web/www/` | The page: pointer input, controls and the 120 Hz test. `style.css` repeats the colors and dock widths of `studio_style.rs` and `main.rs`, and `brushes.js` the drawings of `workbench_art.rs`. Change them together. `pkg/` is built and not committed. |
| `src/tests.rs` | Unit and DX12 hardware integration tests. |

## Coordinate spaces and surfaces

- **Dynamic atlas memory:** Canvas occupies `[0, 0, W, H]` where `W, H` ∈ `128..=4096` (default `1024 × 1024`). Mixing palette occupies `[0, H, 512, 256]`, and custom jar swatches occupy `[512 + slot, H, 1, 1]`.
- **Display mapping:** Viewport coordinates map to physical canvas pixels via `CanvasView`. Stylus input coordinates from Win32 are converted to virtual canvas or palette space respecting window DPI `scale_factor`.
- **Hit testing:** Always clip interaction areas to visible screen bounds (e.g. `palette_clip`, `viewport`) and check overlay popups (`self.overlay`) to prevent painting underneath floating modal cards.

## Performance and safety rules

- `crates/pigment-web` compiles `src/gpu.rs`, `stroke.rs`, `splatter.rs`, `lens.rs`, `cabinet.rs`, `workbench.rs`, `pigment.rs` and `shader_progress.rs`. Mark anything there that needs files, threads, blocking waits or other desktop modules with `#[cfg(not(target_arch = "wasm32"))]`.
- Only run one build at a time. Active Windows processes lock the output executable (`pigment-studio-ink.exe`), causing `os error 5 (Access is denied)` during linking. Close running instances before invoking `cargo build` or `cargo test`.
- The user's Desktop shortcut opens their installed release, not a source build. Start source builds from `target\release\pigment-studio-ink.exe` for manual testing.
- Keep the Win32 pointer subclass callback (`window_proc`) fast and non-blocking; do not allocate heavily inside input handlers.
- Maintain pigment mass conservation in compute passes (verified via `totals` checks in DX12 tests).
- Never block the UI thread on GPU readback or image encoding; run PNG/project exports on background threads via `mpsc::channel`.
- Keep undo memory bounded dynamically by canvas resolution (adaptive GPU snapshot ring + deterministic recording replay up to 64 steps).
- Follow [TESTING.md](TESTING.md) for local verification before committing changes.
